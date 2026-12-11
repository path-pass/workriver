import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { Holder } from './hold'

// A scroller and its rows' box made by hand: the browser's layout is what the test says it is.
// The view is 100 px high over 1000 px of rows; a clamp is the scroller stopping at its new end.
function view() {
  const s = Object.assign(new EventTarget(), {
    scrollTop: 0,
    clientHeight: 100,
    scrollHeight: 1000,
    getBoundingClientRect: () => ({ top: 0, bottom: 100 }),
  })
  // A write of scrollTop is taken within the range, as a browser takes it; its real end may be
  // a fraction off the one the integer sizes give (`real`).
  let top = 0
  const end = { real: undefined as number | undefined }
  Object.defineProperty(s, 'scrollTop', { get: () => top, set: (t: number) => (top = Math.max(0, Math.min(t, end.real ?? s.scrollHeight - s.clientHeight))) })
  const box = Object.assign(new EventTarget(), { children: [] as Element[], getBoundingClientRect: () => ({ top: -s.scrollTop }) })
  /** A row from `y` to `y + height` in the box. */
  const row = (y: number, height: number) => {
    const r = { y, parentElement: box, getBoundingClientRect: () => ({ top: r.y - s.scrollTop, bottom: r.y + height - s.scrollTop }) }
    box.children.push(r as unknown as Element)
    return r
  }
  const h = new Holder(s as unknown as HTMLElement, box as unknown as HTMLElement, { at: 'free' }, true, () => {})
  const scroll = (top: number) => {
    s.scrollTop = Math.min(top, s.scrollHeight - s.clientHeight)
    s.dispatchEvent(new Event('scroll'))
  }
  const wheel = (dy: number) => s.dispatchEvent(Object.assign(new Event('wheel'), { deltaY: dy }))
  /** The rows below the view shrink to `height`: the browser clamps the view to the new end. */
  const shrink = (height: number) => {
    s.scrollHeight = height
    s.scrollTop = Math.min(s.scrollTop, height - s.clientHeight)
  }
  return { s, h, row, scroll, wheel, shrink, end }
}

beforeEach(() => {
  class Quiet {
    observe() {}
    unobserve() {}
    disconnect() {}
  }
  vi.stubGlobal('ResizeObserver', Quiet)
})
afterEach(() => vi.unstubAllGlobals())

describe('a scrollTop the list did not write is the reader’s (page.md 7.1)', () => {
  it('the reader’s move that ends at the real bottom takes it, by whatever means it came', () => {
    const v = view()
    v.scroll(700)
    expect(v.h.place).toEqual({ at: 'free' })
    v.scroll(900)
    expect(v.h.place).toEqual({ at: 'bottom' })
  })

  it('it is not taken where the rows do not reach the newest', () => {
    const v = view()
    v.h.reaches = false
    v.scroll(900)
    expect(v.h.place).toEqual({ at: 'free' })
  })

  it('the rows below shrinking under a reader who stopped short of the bottom do not take it, put first or not', () => {
    for (const putFirst of [true, false]) {
      const v = view()
      v.scroll(700)
      v.scroll(800)
      v.shrink(850)
      if (putFirst) v.h.put()
      v.s.dispatchEvent(new Event('scroll'))
      const order = putFirst ? 'put, then the scroll' : 'the scroll alone'
      expect(v.h.place, order).toEqual({ at: 'free' })
      // A commit of the list that changes no height (a message's text replaced), then a message.
      v.h.before()
      v.h.committed()
      expect(v.h.place, `${order}, then a commit`).toEqual({ at: 'free' })
      v.s.scrollHeight = 900
      v.h.put()
      expect(v.h.place, `${order}, then a commit and a message`).toEqual({ at: 'free' })
      expect(v.s.scrollTop, `${order}: the view stays where the clamp left it`).toBe(750)
    }
  })

  it('the reader’s move to the bottom takes it when the list’s own correction came before its scroll', () => {
    const v = view()
    v.row(0, 650)
    const tall = v.row(650, 350)
    v.scroll(700)
    // The reader's move, its scroll not come yet; then a row above grows by 20 px and the list
    // moves the view by as much.
    v.s.scrollTop = 900
    tall.y = 670
    v.s.scrollHeight = 1020
    v.h.put()
    expect(v.s.scrollTop).toBe(920)
    v.s.dispatchEvent(new Event('scroll'))
    expect(v.h.place).toEqual({ at: 'bottom' })
  })

  it('a move of one pixel is the reader’s, both ways', () => {
    const v = view()
    v.h.place = { at: 'bottom' }
    v.h.put()
    v.scroll(899)
    expect(v.h.place, 'one pixel up from the bottom').toEqual({ at: 'free' })
    v.s.scrollHeight = 1100
    v.h.put()
    expect(v.s.scrollTop, 'a message then is not followed').toBe(899)
    const w = view()
    w.scroll(700)
    w.scroll(899)
    expect(w.h.place, 'one pixel short of the bottom').toEqual({ at: 'free' })
    w.scroll(900)
    expect(w.h.place, 'then the bottom').toEqual({ at: 'bottom' })
  })

  it('a fraction of a pixel read back is compared as it is: the list’s own write is its own, the reader’s move is found', () => {
    // The real end is half a pixel short of what the integer sizes give.
    const v = view()
    v.end.real = 899.5
    v.h.place = { at: 'bottom' }
    v.h.put()
    expect(v.s.scrollTop).toBe(899.5)
    v.s.dispatchEvent(new Event('scroll'))
    expect(v.h.place, 'the list’s own write, read back').toEqual({ at: 'bottom' })
    v.scroll(899)
    expect(v.h.place, 'half a pixel up from the real bottom').toEqual({ at: 'free' })
    // The list's own fractional write (a row above grew by half a pixel) is not the reader's.
    const w = view()
    const above = w.row(0, 100)
    const below = w.row(100, 900)
    w.scroll(500)
    above.y = 0
    below.y = 100.5
    w.s.scrollHeight = 1001
    w.h.put()
    expect(w.s.scrollTop).toBe(500.5)
    w.s.dispatchEvent(new Event('scroll'))
    below.y = 101
    w.h.put()
    expect(w.s.scrollTop, 'the next half pixel moves the view by as much').toBe(501)
  })

  it('the list’s own writes are not the reader’s: at the bottom, the rows growing are followed', () => {
    const v = view()
    v.h.place = { at: 'bottom' }
    v.h.put()
    v.s.dispatchEvent(new Event('scroll'))
    v.s.scrollHeight = 1200
    v.h.put()
    v.s.dispatchEvent(new Event('scroll'))
    expect(v.h.place).toEqual({ at: 'bottom' })
    expect(v.s.scrollTop).toBe(1100)
  })

  it('a move away from the bottom lets it go, and the next placement leaves the view where the reader put it', () => {
    const v = view()
    v.h.place = { at: 'bottom' }
    v.h.put()
    // A key, a touch or the bar: no input is listened to, the move is found.
    v.s.scrollTop = 600
    v.s.scrollHeight = 1200
    v.h.put()
    expect(v.h.place).toEqual({ at: 'free' })
    expect(v.s.scrollTop).toBe(600)
  })

  it('a turn of the wheel toward the older lets go at once, where the view can move that way', () => {
    const v = view()
    v.h.place = { at: 'bottom' }
    v.h.put()
    v.wheel(100)
    expect(v.h.place, 'a turn down').toEqual({ at: 'bottom' })
    v.wheel(-100)
    expect(v.h.place, 'a turn up, its move not seen yet').toEqual({ at: 'free' })
    const short = view()
    short.s.scrollHeight = 100
    short.h.place = { at: 'bottom' }
    short.h.put()
    short.wheel(-100)
    expect(short.h.place, 'a list shorter than its view').toEqual({ at: 'bottom' })
  })

  it('a scrolling key up lets go at once; a key down, or one something took before, does not', () => {
    const at = () => {
      const v = view()
      v.h.place = { at: 'bottom' }
      v.h.put()
      return v
    }
    const key = (key: string, shiftKey = false, taken = false) => {
      const v = at()
      const e = new KeyboardEvent('keydown', { key, shiftKey, cancelable: true })
      if (taken) e.preventDefault()
      v.s.dispatchEvent(e)
      return v.h.place.at
    }
    for (const k of ['PageUp', 'ArrowUp', 'Home']) expect(key(k), k).toBe('free')
    expect(key(' ', true), 'Shift+Space').toBe('free')
    for (const k of ['PageDown', 'ArrowDown', 'End', ' ', 'a']) expect(key(k), k).toBe('bottom')
    expect(key('PageUp', false, true), 'taken before').toBe('bottom')
  })

  it('a touch lets go once its finger has moved down past the slop; sideways or a tremble does not', () => {
    const drag = (points: [number, number][]) => {
      const v = view()
      v.h.place = { at: 'bottom' }
      v.h.put()
      const touch = (type: string, [x, y]: [number, number]) => v.s.dispatchEvent(Object.assign(new Event(type), { touches: [{ identifier: 0, clientX: x, clientY: y }] }))
      touch('touchstart', points[0]!)
      for (const p of points.slice(1)) touch('touchmove', p)
      return v.h.place.at
    }
    expect(drag([[100, 50], [100, 60], [100, 90]]), 'down 40 px').toBe('free')
    expect(drag([[100, 50], [140, 50], [180, 55]]), 'sideways').toBe('bottom')
    expect(drag([[100, 50], [100, 58]]), 'a tremble').toBe('bottom')
    expect(drag([[100, 90], [100, 50]]), 'up: toward the newest').toBe('bottom')
  })

  it('a wheel that does not scroll the list lets nothing go: a zoom, one taken before, one a scroller inside takes', () => {
    const turn = (e: { ctrlKey?: boolean; taken?: boolean; inner?: number }) => {
      const v = view()
      v.h.place = { at: 'bottom' }
      v.h.put()
      const ev = Object.assign(new Event('wheel', { cancelable: true }), { deltaY: -100, ctrlKey: e.ctrlKey ?? false })
      if (e.taken) ev.preventDefault()
      // A scroller inside a row, at `inner` px from its own top.
      if (e.inner !== undefined) Object.defineProperty(ev, 'target', { value: { scrollTop: e.inner, parentElement: v.s } })
      v.s.dispatchEvent(ev)
      return v.h.place.at
    }
    expect(turn({}), 'a plain turn up').toBe('free')
    expect(turn({ ctrlKey: true }), 'a zoom').toBe('bottom')
    expect(turn({ taken: true }), 'taken before').toBe('bottom')
    expect(turn({ inner: 30 }), 'a scroller inside that can go up').toBe('bottom')
    expect(turn({ inner: 0 }), 'a scroller inside at its top').toBe('free')
  })

  it('a touch is one finger’s: a second ends its claim until the touches end', () => {
    const v = view()
    v.h.place = { at: 'bottom' }
    v.h.put()
    const touch = (type: string, ...fingers: [number, number][]) =>
      v.s.dispatchEvent(Object.assign(new Event(type), { touches: fingers.map(([identifier, clientY]) => ({ identifier, clientX: 100, clientY })) }))
    // A pinch: the first finger moves down past the slop while the second is on.
    touch('touchstart', [0, 50])
    touch('touchstart', [0, 50], [1, 80])
    touch('touchmove', [0, 90], [1, 60])
    expect(v.h.place.at, 'two fingers').toBe('bottom')
    // The second lifted: the first moving on is still the pinch's.
    touch('touchmove', [0, 120])
    expect(v.h.place.at, 'one finger left of the pinch').toBe('bottom')
    // The touches ended; a new touch of one finger is heard.
    touch('touchstart', [2, 50])
    touch('touchmove', [2, 90])
    expect(v.h.place.at, 'a new touch').toBe('free')
  })
})
