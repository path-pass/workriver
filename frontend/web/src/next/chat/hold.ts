// The place of the conversation's list (page.md 7.1), and its one writer: nothing else writes
// the scroller's scrollTop (its own `overflow-anchor: none` keeps the browser's anchoring out).
// The place is the list's bottom, the message jumped to at the view's middle, or the reader's
// own place, held by a row. Every row is in the DOM at its real size, so the place is put from
// real sizes alone, before the browser paints: after each commit of the list (`committed`, from
// its layout effect); after any change inside a row that is not the list's commit (a
// MutationObserver: a row's lazy Markdown drawn, "show all"), in the microtask after it, before
// any frame; and when a row, the rows' box or the view changes size (a ResizeObserver: each row
// is observed, so two rows changing by equal and opposite amounts are seen). No timer, no
// animation, no clock.
//
// The reader's place is a row and its top in the rows' box (`y`, fractions kept): rows above it
// that come, go or change size move it in the box, and the view is moved by that difference. A
// reader's move does not change it (the view moves, not the box), so a correction never takes
// back a move of the reader's, even one whose scroll event has not come yet. The view is moved
// from where it was before the list's commit changed the rows (`before`, in the same task, so
// no move of the reader's falls between): rows dropped above shorten the scroll range, and the
// browser would have clamped the view to its new end first.
//
// **Letting go is liberal, taking the bottom again is strict.** The reader lets go of the
// message at once by a turn of the wheel, a touch moving, a scrolling key, or a scroll while a
// pointer is held on the list (its bar); of the bottom by any of these that can move the view
// from it (up: a turn down or a key down at the bottom moves nothing, and the wheel's last turns
// after it has come back must not let go again). The list takes its bottom again only inside the
// reader's own move toward the newest: the reader's last input is one that can move the view
// that way (a turn of the wheel down, a key down, a touch, the pointer held on the list:
// `toward`), and a scroll then moves the view toward the newest beyond the list's own writes
// (`seen`) and ends at the real bottom of rows that reach the newest. Nothing else takes it: an
// input toward the older, or the view seen moving toward the older, ends the reader's move; a
// range that shrinks under the view (the browser clamps it to its new end) moves it toward the
// older; the list's own corrections are not the reader's.

/** The keys that scroll a list that has the focus, up (toward the older) or down. */
const UP = new Set(['ArrowUp', 'PageUp', 'Home'])
const DOWN = new Set(['ArrowDown', 'PageDown', 'End'])

import type { Zone } from './window'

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
  private held = false
  /** The reader's last input can move the view toward the newest (a move that may take the bottom again). */
  private toward = false
  /** The view's scrollTop at the last scroll, moved by the list's own writes since. */
  private seen: number
  private readonly sized = new ResizeObserver(() => this.put())
  private readonly changed = new MutationObserver(() => this.put())
  private readonly watched = new Set<Element>()
  /** The view's scrollTop just before the list's commit changed the rows. */
  private base: number | null = null

  constructor(
    private readonly scroller: HTMLElement,
    /** The rows' box: each child is a row, `data-row` its message's id. */
    private readonly box: HTMLElement,
    public place: Place,
    /** Whether the rows reach the newest: only then is the bottom taken again. */
    public reaches: boolean,
    private readonly meets: (m: Meets) => void,
  ) {
    this.seen = scroller.scrollTop
    scroller.addEventListener('scroll', this.scrolled, { passive: true })
    scroller.addEventListener('wheel', this.wheel, { passive: true })
    scroller.addEventListener('touchmove', this.touch, { passive: true })
    scroller.addEventListener('keydown', this.key)
    scroller.addEventListener('pointerdown', this.down)
    window.addEventListener('pointerup', this.up)
    window.addEventListener('pointercancel', this.up)
    this.sized.observe(scroller)
    this.sized.observe(box)
    this.changed.observe(box, { subtree: true, childList: true, characterData: true, attributes: true })
  }

  close() {
    this.sized.disconnect()
    this.changed.disconnect()
    this.scroller.removeEventListener('scroll', this.scrolled)
    this.scroller.removeEventListener('wheel', this.wheel)
    this.scroller.removeEventListener('touchmove', this.touch)
    this.scroller.removeEventListener('keydown', this.key)
    this.scroller.removeEventListener('pointerdown', this.down)
    window.removeEventListener('pointerup', this.up)
    window.removeEventListener('pointercancel', this.up)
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
    if (this.place.at === 'bottom') this.release()
  }

  /** Puts the list at its place, then says what the view meets. */
  put() {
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

  /**
   * The list's own write of the view's place, from where it was before the list's commit (or
   * now): `seen` moves by as much, so a move of the reader's whose scroll has not come yet is
   * still told apart, and a clamp the write did not undo still reads as a move toward the older.
   */
  private write(top: number) {
    const from = this.base ?? this.scroller.scrollTop
    this.scroller.scrollTop = top
    this.seen += this.scroller.scrollTop - from
  }

  /** The reader's row back where it was in the view: the view moved by what moved it in the box. */
  private settle() {
    const a = this.anchor
    if (a === null || a.row.parentElement !== this.box) return this.choose()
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

  private release() {
    this.place = { at: 'free' }
    this.choose()
  }

  /** Input that moves the view (`up`: toward the older; none: either way). */
  private moved(up?: boolean) {
    if (this.place.at === 'centre' || (this.place.at === 'bottom' && up !== false)) this.release()
  }

  private readonly wheel = (e: WheelEvent) => {
    if (e.deltaY === 0) return
    this.toward = e.deltaY > 0
    this.moved(e.deltaY < 0)
  }

  private readonly touch = () => {
    this.toward = true
    this.moved()
  }

  private readonly key = (e: KeyboardEvent) => {
    const up = UP.has(e.key) || (e.key === ' ' && e.shiftKey)
    if (!up && !DOWN.has(e.key) && e.key !== ' ') return
    this.toward = !up
    this.moved(up)
  }

  private readonly down = () => {
    this.held = true
    this.toward = true
  }
  private readonly up = () => (this.held = false)

  private readonly scrolled = () => {
    const s = this.scroller
    const moved = s.scrollTop - this.seen
    this.seen = s.scrollTop
    if (moved < 0) this.toward = false
    if (this.held) this.moved()
    if (this.place.at === 'free') {
      this.settle()
      this.choose()
      if (moved > 0 && this.toward && this.reaches && this.gap() <= 1) this.place = { at: 'bottom' }
    }
    this.tell()
  }
}
