import { describe, expect, it } from 'vitest'
import { HOLD_MS, MOVING_MS, scrolling, type Scroller } from './scrolling'

/** A scroller whose scroll events the test sends, and a clock it sets. */
function fake() {
  const ls = new Set<() => void>()
  const el: Scroller = {
    scrollTop: 0,
    scrollTo(o?: ScrollToOptions | number) {
      el.scrollTop = typeof o === 'object' ? (o.top ?? el.scrollTop) : el.scrollTop
    },
    scrollBy(o?: ScrollToOptions | number) {
      el.scrollTop += typeof o === 'object' ? (o.top ?? 0) : 0
    },
    addEventListener: (_: string, f: () => void) => void ls.add(f),
    removeEventListener: (_: string, f: () => void) => void ls.delete(f),
  } as Scroller
  let t = 0
  return { el, scroll: () => ls.forEach(f => f()), at: (ms: number) => void (t = ms), now: () => t }
}

describe('who moves the view', () => {
  it('a scroll the list made is not the reader’s', () => {
    const f = fake()
    const s = scrolling(f.el, f.now)
    f.el.scrollTo({ top: 100 })
    f.scroll()
    f.el.scrollBy({ top: -40 })
    f.scroll()
    expect(s.moving()).toBe(false)
  })

  it('a scroll that ends anywhere else is the reader’s, whatever moved it, for a while', () => {
    const f = fake()
    const s = scrolling(f.el, f.now)
    // The scrollbar dragged, momentum: no input event, only the scroll.
    f.el.scrollTop = 50
    f.scroll()
    expect(s.moving()).toBe(true)
    f.at(MOVING_MS + 1)
    expect(s.moving()).toBe(false)
  })

  it('a restore runs only while the reader is still', () => {
    const f = fake()
    const s = scrolling(f.el, f.now)
    let ran = 0
    s.restore(() => ran++)
    f.el.scrollTop = 50
    f.scroll()
    s.restore(() => ran++)
    expect(ran).toBe(1)
  })

  it('once the reader moves, the restore’s later moves are dropped; the list’s own corrections are not', () => {
    const f = fake()
    const s = scrolling(f.el, f.now)
    s.restore(() => f.el.scrollTo({ top: 300 }))
    f.scroll()
    expect(f.el.scrollTop).toBe(300)
    f.at(100)
    f.el.scrollTop = 250
    f.scroll()
    // The restore tries again after measuring: the reader moved, so the view stays.
    f.el.scrollTo({ top: 300 })
    expect(f.el.scrollTop).toBe(250)
    f.el.scrollBy({ top: 20 })
    expect(f.el.scrollTop).toBe(270)
    // Its time over, the list moves the view again.
    f.at(HOLD_MS + 1)
    f.el.scrollTo({ top: 0 })
    expect(f.el.scrollTop).toBe(0)
  })

  it('stopped, the scroller is as it was', () => {
    const f = fake()
    const to = f.el.scrollTo
    const s = scrolling(f.el, f.now)
    s.stop()
    expect(f.el.scrollTo).toBe(to)
    f.el.scrollTop = 9
    f.scroll()
    expect(s.moving()).toBe(false)
  })
})
