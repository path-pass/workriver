import { describe, expect, it } from 'vitest'
import { dropFrom, windowOf } from './window'

describe('what the list keeps and reads, by one distance (page.md 7.1)', () => {
  it('keeps empty pages at the edges it is reading through, and one drawn page below the zone', () => {
    expect(windowOf([0, 0, 5], 5, { first: -1, last: 2 })).toEqual({ from: 0, to: 2, older: true, onward: false })
    expect(windowOf([5, 0, 0], 5, { first: 1, last: 4 }, false)).toEqual({ from: 0, to: 2, older: false, onward: true })
    expect(windowOf([5, 0, 0, 2, 3], 10, { first: 1, last: 4 }, false)).toEqual({ from: 0, to: 3, older: false, onward: false })
  })

  it('keeps the pages of the rows in the zone, and reads at no end the zone does not reach past', () => {
    // A page of 50 read back, then eleven messages that came one at a time: a page each. The
    // zone holds the last 20 rows.
    const pages = [50, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1]
    expect(windowOf(pages, 61, { first: 41, last: 61 })).toEqual({ from: 0, to: 11, older: false, onward: true })
    expect(windowOf(pages, 61, { first: 41, last: 60 })).toEqual({ from: 0, to: 11, older: false, onward: false })
  })

  it('drops a page that lies wholly outside the zone, one row long or fifty, but the one just below it', () => {
    expect(windowOf([50, 50, 50], 150, { first: 60, last: 120 })).toEqual({ from: 1, to: 2, older: false, onward: false })
    expect(windowOf([1, 1, 50, 1], 53, { first: 3, last: 50 })).toEqual({ from: 2, to: 3, older: false, onward: false })
    expect(windowOf([1, 1, 50, 1, 1], 54, { first: 3, last: 50 })).toEqual({ from: 2, to: 3, older: false, onward: false })
  })

  it('reads at an end the zone reaches past', () => {
    expect(windowOf([50, 50], 100, { first: -1, last: 40 })).toEqual({ from: 0, to: 1, older: true, onward: false })
    expect(windowOf([50, 50], 100, { first: 60, last: 100 })).toEqual({ from: 1, to: 1, older: false, onward: true })
    expect(windowOf([10], 10, { first: -1, last: 10 })).toEqual({ from: 0, to: 0, older: true, onward: true })
  })

  it('holds one page below the zone; a list that does not reach the newest reads on once the zone meets its last page', () => {
    // The zone in the middle page: the page below it is kept, nothing read.
    expect(windowOf([50, 50, 50, 50], 200, { first: 60, last: 90 }, false)).toEqual({ from: 1, to: 2, older: false, onward: false })
    // The zone meets the last page: it is read on, before the page above goes.
    expect(windowOf([50, 50, 50], 150, { first: 60, last: 110 }, false)).toEqual({ from: 1, to: 2, older: false, onward: true })
    // At the newest the page below the zone is kept too, and nothing is read on.
    expect(windowOf([50, 50, 50, 50], 200, { first: 60, last: 90 }, true)).toEqual({ from: 1, to: 2, older: false, onward: false })
    expect(windowOf([50, 50, 50], 150, { first: 60, last: 110 }, true)).toEqual({ from: 1, to: 2, older: false, onward: false })
  })

  it('drops above only as much as is left to scroll below the view, or at the very bottom', () => {
    const tops = [-9000, -5000, -2000, 0]
    expect(dropFrom(tops, 2, 7000)).toBe(2)
    expect(dropFrom(tops, 2, 6999)).toBe(1)
    expect(dropFrom(tops, 2, 3999)).toBe(0)
    expect(dropFrom(tops, 2, 0)).toBe(2)
    expect(dropFrom(tops, 0, 10)).toBe(0)
  })

  it('a row past the pages held (the user’s own, not written yet) is the last page’s', () => {
    expect(windowOf([50, 50], 102, { first: 90, last: 101 })).toEqual({ from: 1, to: 1, older: false, onward: false })
  })
})

// The list over rows of given heights, a view that stays on its rows, and a service of pages of
// 50: whatever the rows' heights, the view's height and where it stands, the list comes to rest
// (asks nothing more) and reads no page twice.
describe('the list at rest asks nothing more (u239 architecture review, P1-1)', () => {
  /** Rows by height, the view `view` high whose top is `at` px below the top of row `anchor`. */
  function settle(heights: (pos: number) => number, total: number, view: number, start: { pages: number[]; anchor: number; at: number; lo?: number }) {
    // Held: positions [lo, hi) of the conversation 0..total, in pages (row counts).
    let pages = [...start.pages]
    let lo = start.lo ?? total - pages.reduce((a, b) => a + b, 0)
    const asked: string[] = []
    for (let turn = 0; turn < 50; turn++) {
      const rows = pages.reduce((a, b) => a + b, 0)
      let y = 0
      const tops: number[] = []
      for (let k = 0; k < rows; k++) {
        tops.push(y)
        y += heights(lo + k)
      }
      const vTop = tops[start.anchor - lo]! + start.at
      const zTop = vTop - view
      const zBottom = vTop + 2 * view
      // The rows that meet the zone; -1 and `rows` where it reaches past the list's top or bottom.
      const meets = tops.map((t, k) => t < zBottom && t + heights(lo + k) > zTop)
      const first = tops[0]! > zTop ? -1 : meets.indexOf(true)
      const last = y < zBottom ? rows : meets.lastIndexOf(true)
      const w = windowOf(pages, rows, { first, last }, lo + rows >= total)
      const dropped = w.from > 0 || w.to < pages.length - 1
      lo += pages.slice(0, w.from).reduce((a, b) => a + b, 0)
      pages = pages.slice(w.from, w.to + 1)
      if (w.older && lo > 0) {
        const n = Math.min(50, lo)
        asked.push(`before ${lo}`)
        lo -= n
        pages = [n, ...pages]
      } else if (w.onward && lo + pages.reduce((a, b) => a + b, 0) < total) {
        const end = lo + pages.reduce((a, b) => a + b, 0)
        asked.push(`after ${end}`)
        pages = [...pages, Math.min(50, total - end)]
      } else if (!dropped) return { asked, pages, lo, last }
    }
    throw new Error(`never at rest: ${asked.slice(-4).join(', ')}`)
  }

  const once = (asked: string[]) => expect(new Set(asked).size, asked.join(', ')).toBe(asked.length)

  it('A: eleven messages that came one at a time under a reader at the bottom', () => {
    const r = settle(() => 80, 111, 800, { pages: [50, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1], anchor: 101, at: 1 })
    once(r.asked)
  })

  it('B: pages of 50 rows shorter than the view', () => {
    const r = settle(() => 24, 1000, 1300, { pages: [50, 50, 50], anchor: 900, at: 1 })
    once(r.asked)
  })

  it('C: a list away from the newest, wherever the view stands in it, holds a page below the zone at rest', () => {
    for (let seed = 1; seed <= 200; seed++) {
      const h = (pos: number) => 10 + ((pos * 7919 + seed * 104729) % 397)
      const view = 200 + ((seed * 31) % 1200)
      const r = settle(h, 2000, view, { pages: [50, 50], lo: 500, anchor: 530 + (seed % 60), at: seed % 50 })
      once(r.asked)
      expect(r.pages.length, 'pages held at rest').toBeLessThanOrEqual(view > 1000 ? 8 : 6)
      const rows = r.pages.reduce((a, b) => a + b, 0)
      if (r.lo + rows < 2000) expect(r.last, 'the zone ends above the last page held').toBeLessThan(rows - r.pages.at(-1)!)
    }
  })

  it('a row that straddles the zone’s top edge, and rows of every height', () => {
    for (let seed = 1; seed <= 200; seed++) {
      const h = (pos: number) => 10 + ((pos * 7919 + seed * 104729) % 397)
      const view = 200 + ((seed * 31) % 1200)
      const r = settle(h, 400, view, { pages: [50, 50], anchor: 330 + (seed % 60), at: seed % 50 })
      once(r.asked)
    }
  })
})
