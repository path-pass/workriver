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
  return { s, h, row, scroll, wheel, shrink }
}

beforeEach(() => {
  class Quiet {
    observe() {}
    unobserve() {}
    disconnect() {}
  }
  vi.stubGlobal('ResizeObserver', Quiet)
  vi.stubGlobal('MutationObserver', Quiet)
})
afterEach(() => vi.unstubAllGlobals())

describe('the bottom is taken again only inside the reader’s own move toward the newest (page.md 7.1)', () => {
  it('the reader turning the wheel down to the bottom takes it', () => {
    const v = view()
    v.scroll(700)
    v.wheel(100)
    v.scroll(900)
    expect(v.h.place).toEqual({ at: 'bottom' })
  })

  it('the rows below shrinking under a reader who stopped short of the bottom do not take it, put first or not', () => {
    for (const putFirst of [true, false]) {
      const v = view()
      v.scroll(700)
      v.wheel(100)
      v.scroll(800)
      v.shrink(850)
      if (putFirst) v.h.put()
      v.s.dispatchEvent(new Event('scroll'))
      expect(v.h.place, putFirst ? 'put, then the scroll' : 'the scroll alone').toEqual({ at: 'free' })
    }
  })

  it('the reader’s move to the bottom takes it when the list’s own correction came before its scroll', () => {
    const v = view()
    v.row(0, 650)
    const tall = v.row(650, 350)
    v.scroll(700)
    v.wheel(100)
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

  it('a scroll to the bottom that no input of the reader’s toward the newest made does not take it', () => {
    const v = view()
    v.scroll(900)
    expect(v.h.place).toEqual({ at: 'free' })
    const w = view()
    w.scroll(800)
    w.wheel(-100)
    w.scroll(900)
    expect(w.h.place).toEqual({ at: 'free' })
  })
})
