// The place of the conversation's list (page.md 7.1), and its one writer: nothing else writes
// the scroller's scrollTop (its own `overflow-anchor: none` keeps the browser's anchoring out).
// The place is the list's bottom, the message jumped to at the view's middle, or the reader's
// own place, held by a row. Every row is in the DOM at its real size, so the place is put from
// real sizes alone, before the browser paints: after each commit of the list (`committed`, from
// its layout effect), and when a row, the rows' box or the view changes size (a ResizeObserver,
// told after layout and before paint: each row is observed, so two rows changing by equal and
// opposite amounts are seen, and a change inside a row that is not the list's commit, a row's
// lazy Markdown drawn or "show all", is one of its size). No timer, no animation, no clock.
//
// The reader's place is a row and its top in the rows' box (`y`, fractions kept), kept in every
// place: rows above it that come, go or change size move it in the box, and a free view is moved
// by that difference. The view is moved from where it was before the list's commit changed the
// rows (`before`, in the same task, so no move of the reader's falls between): rows dropped above
// shorten the scroll range, and the browser would have clamped the view to its new end first.
//
// **A scrollTop the list did not write is the reader's; and because WebKit runs an input's
// scroll where the main thread does not see it yet, an input toward the older that can scroll
// lets go at once.** The list remembers the scrollTop read back after its last write (`last`).
// At each placement and each scroll, a scrollTop found that is not `last`, the same number,
// fractions and all, is the reader's move, by any means (the bar, a find, a focus too), but
// one: the browser clamping the view to the end of a range that shrank, the one move it makes
// by itself, and where it leaves the view is then the list's (that end, as the integer sizes
// give it, is known to within a pixel). The reader's move lets the place go; it is taken again
// as the bottom when the move ends, once the reader's row is kept, within a pixel of the
// bottom of rows that reach the newest. Nothing else takes it. The inputs are three, each heard
// only toward the older and where it can scroll the list that way (`scrollTop > 0`; a wheel
// that zooms, that something took before, or that a scroller inside the list takes does not
// scroll it; a touch is one finger's, and a second ends its claim until the touches end): a
// turn of the wheel up; a scrolling key up (PageUp, ArrowUp, Home, Shift+Space) that nothing
// took before (not prevented, not in a text field); a touch whose finger has moved down from
// where it started by more than the slop. Nothing lets go without its direction; nothing else
// listens.

import type { Zone } from './window'

/** The keys that scroll a list toward the older (Shift+Space too). */
const UP = new Set(['PageUp', 'ArrowUp', 'Home'])
/** How far a finger moves before a touch is a drag (px): less is a tap's tremble. */
const SLOP = 10

/** A text field, where the keys write and move the caret rather than scroll the list. */
function typed(t: EventTarget | null) {
  return t instanceof HTMLElement && (t.isContentEditable || t.matches('input, textarea, select'))
}

export type Place = { at: 'bottom' } | { at: 'centre'; id: string } | { at: 'free' }

/** What the view meets after a placement or a scroll: its rows (indexes in the box), and the zone's (window.ts). */
export interface Meets {
  first: number
  last: number
  zone: Zone
}

export class Holder {
  /** The reader's row and its top in the box. */
  private anchor: { row: Element; y: number } | null = null
  /** The scrollTop read back after the list's last write, or the reader's move it last found. */
  private last: number
  private readonly sized = new ResizeObserver(() => this.put())
  private readonly watched = new Set<Element>()
  /** The view's scrollTop just before the list's commit changed the rows. */
  private base: number | null = null
  /** The touch heard: its one finger, and where it started; none once a second came, until the touches end. */
  private touched: { id: number; y: number } | null = null

  constructor(
    private readonly scroller: HTMLElement,
    /** The rows' box: each child is a row, `data-row` its message's id. */
    private readonly box: HTMLElement,
    public place: Place,
    /** Whether the rows reach the newest: only then is the bottom taken again. */
    public reaches: boolean,
    private readonly meets: (m: Meets) => void,
  ) {
    this.last = scroller.scrollTop
    scroller.addEventListener('scroll', this.scrolled, { passive: true })
    scroller.addEventListener('wheel', this.wheel, { passive: true })
    scroller.addEventListener('keydown', this.key)
    scroller.addEventListener('touchstart', this.touch, { passive: true })
    scroller.addEventListener('touchmove', this.drag, { passive: true })
    this.sized.observe(scroller)
    this.sized.observe(box)
  }

  close() {
    this.sized.disconnect()
    this.scroller.removeEventListener('scroll', this.scrolled)
    this.scroller.removeEventListener('wheel', this.wheel)
    this.scroller.removeEventListener('keydown', this.key)
    this.scroller.removeEventListener('touchstart', this.touch)
    this.scroller.removeEventListener('touchmove', this.drag)
  }

  /** Just before a commit of the list changes the rows. */
  before() {
    this.base = this.scroller.scrollTop
  }

  /** After a commit of the list: its rows watched, and the list put at its place. */
  committed() {
    for (const row of this.watched) {
      if (row.parentElement !== this.box) {
        this.sized.unobserve(row)
        this.watched.delete(row)
      }
    }
    for (const row of this.box.children) {
      if (!this.watched.has(row)) {
        this.watched.add(row)
        this.sized.observe(row, { box: 'border-box' })
      }
    }
    this.put()
    this.base = null
  }

  /** The bottom is let go of: rows read on below a list that does not reach the newest are not new messages. */
  letGo() {
    if (this.place.at === 'bottom') this.place = { at: 'free' }
  }

  /** Puts the list at its place, then says what the view meets. */
  put() {
    const moved = this.look()
    const s = this.scroller
    // As far as the scroller goes: it stops at its own end.
    if (this.place.at === 'bottom') this.write(s.scrollHeight)
    else if (this.place.at === 'centre') {
      const row = this.row(this.place.id)
      if (row) {
        const r = row.getBoundingClientRect()
        this.to(s.scrollTop + r.top + r.height / 2 - (s.getBoundingClientRect().top + s.clientHeight / 2))
      }
    } else this.settle()
    this.after(moved)
  }

  /** Whether the reader moved the view: a scrollTop the list did not write. Its move lets go. */
  private look() {
    const s = this.scroller
    const found = this.base ?? s.scrollTop
    // What the list wrote, read back: the same number, fractions and all.
    if (found === this.last) return false
    // The browser's clamp to a range that shrank: at its end, which the integer sizes give to
    // within a pixel. Where it leaves the view is the list's now.
    if (this.base === null && found < this.last && Math.abs(found - (s.scrollHeight - s.clientHeight)) < 1) {
      this.last = found
      return false
    }
    this.last = found
    this.place = { at: 'free' }
    return true
  }

  /** The reader's row chosen anew; the bottom taken again where the reader's move ends at it. */
  private after(moved: boolean) {
    this.choose()
    if (moved && this.reaches && this.gap() < 1) this.place = { at: 'bottom' }
    this.tell()
  }

  private row(id: string): Element | undefined {
    return [...this.box.children].find(r => (r as HTMLElement).dataset.row === id)
  }

  private y(row: Element) {
    return row.getBoundingClientRect().top - this.box.getBoundingClientRect().top
  }

  private to(top: number) {
    if (Math.abs(this.scroller.scrollTop - top) >= 0.5) this.write(top)
  }

  /** The list's own write of the view's place: what the scroller took is remembered as the list's. */
  private write(top: number) {
    this.scroller.scrollTop = top
    this.last = this.scroller.scrollTop
  }

  /** The reader's row back where it was in the view: the view moved by what moved it in the box. */
  private settle() {
    const a = this.anchor
    if (a === null || a.row.parentElement !== this.box) return
    const d = this.y(a.row) - a.y
    if (Math.abs(d) < 0.5) return
    const before = this.base ?? this.scroller.scrollTop
    this.write(before + d)
    // What the scroller took (it rounds, or stops at an end): the rest is put at the next time.
    a.y += this.scroller.scrollTop - before
  }

  /** The reader's row: the first whose bottom is below the view's top. */
  private choose() {
    const top = this.scroller.getBoundingClientRect().top
    const row = [...this.box.children].find(r => r.getBoundingClientRect().bottom > top)
    this.anchor = row ? { row, y: this.y(row) } : null
  }

  /** How far the view is from the end, as the integer sizes give it (to within a pixel). */
  private gap() {
    const s = this.scroller
    return s.scrollHeight - s.clientHeight - s.scrollTop
  }

  private tell() {
    const s = this.scroller
    const v = s.getBoundingClientRect()
    // The zone: the view and one view's height on each side of it.
    const top = v.top - s.clientHeight
    const bottom = v.bottom + s.clientHeight
    const rows = [...this.box.children].map(r => r.getBoundingClientRect())
    let first = -1
    let last = -1
    const zone = { first: -1, last: -1 }
    rows.forEach((b, k) => {
      if (b.bottom > v.top && b.top < v.bottom) {
        if (first < 0) first = k
        last = k
      }
      if (b.bottom > top && b.top < bottom) {
        if (zone.first < 0) zone.first = k
        zone.last = k
      }
    })
    if (rows.length > 0 && rows[0]!.top > top) zone.first = -1
    if (rows.length > 0 && rows[rows.length - 1]!.bottom < bottom) zone.last = rows.length
    this.meets({ first, last, zone })
  }

  /** An input toward the older: let go at once, where the view can move that way. */
  private older() {
    if (this.scroller.scrollTop > 0) this.place = { at: 'free' }
  }

  private readonly wheel = (e: WheelEvent) => {
    // A zoom, a turn something took before, or one a scroller inside the list takes (one that
    // can move up: only a scroller has a scrollTop) does not scroll the list.
    if (e.deltaY >= 0 || e.ctrlKey || e.defaultPrevented) return
    for (let n = e.target as Element | null; n !== null && n !== this.scroller; n = n.parentElement) if (n.scrollTop > 0) return
    this.older()
  }

  private readonly key = (e: KeyboardEvent) => {
    if (e.defaultPrevented || typed(e.target)) return
    if (UP.has(e.key) || (e.key === ' ' && e.shiftKey)) this.older()
  }

  private readonly touch = (e: TouchEvent) => {
    const t = e.touches[0]!
    this.touched = e.touches.length === 1 ? { id: t.identifier, y: t.clientY } : null
  }

  private readonly drag = (e: TouchEvent) => {
    const at = this.touched
    const t = at && Array.from(e.touches).find(x => x.identifier === at.id)
    if (t && t.clientY - at.y > SLOP) this.older()
  }

  private readonly scrolled = () => {
    const moved = this.look()
    if (this.place.at === 'free') this.settle()
    this.after(moved)
  }
}
