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
// The reader lets go of the message at once by a turn of the wheel, a touch moving, a scrolling
// key, or a scroll while a pointer is held on the list (its bar); of the bottom by any of these
// that can move the view from it (up: a turn down or a key down at the bottom moves nothing,
// and the wheel's last turns after it has come back must not let go again). The list
// takes its bottom again when a scroll brings the view to the bottom of rows that reach the
// newest from a place that was not it: the reader came back.

/** The keys that scroll a list that has the focus, up (toward the older) or down. */
const UP = new Set(['ArrowUp', 'PageUp', 'Home'])
const DOWN = new Set(['ArrowDown', 'PageDown', 'End'])

export type Place = { at: 'bottom' } | { at: 'centre'; id: string } | { at: 'free' }

/** What the view meets after a placement or a scroll: the rows (indexes in the box) and whether it is within a view's height of either end. */
export interface Meets {
  first: number
  last: number
  top: boolean
  bottom: boolean
}

export class Holder {
  /** The reader's row and its top in the box. */
  private anchor: { row: Element; y: number } | null = null
  private held = false
  private wasBottom = false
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
    if (this.place.at === 'bottom') s.scrollTop = s.scrollHeight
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
    if (Math.abs(this.scroller.scrollTop - top) >= 0.5) this.scroller.scrollTop = top
  }

  /** The reader's row back where it was in the view: the view moved by what moved it in the box. */
  private settle() {
    const a = this.anchor
    if (a === null || a.row.parentElement !== this.box) return this.choose()
    const d = this.y(a.row) - a.y
    if (Math.abs(d) < 0.5) return
    const before = this.base ?? this.scroller.scrollTop
    this.scroller.scrollTop = before + d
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
    const rows = [...this.box.children]
    let first = -1
    let last = -1
    rows.forEach((r, k) => {
      const b = r.getBoundingClientRect()
      if (b.bottom > v.top && b.top < v.bottom) {
        if (first < 0) first = k
        last = k
      }
    })
    this.meets({ first, last, top: s.scrollTop < s.clientHeight, bottom: this.gap() < s.clientHeight })
  }

  private release() {
    this.place = { at: 'free' }
    this.choose()
    this.wasBottom = this.gap() <= 1
  }

  /** Input that moves the view (`up`: toward the older; none: either way). */
  private moved(up?: boolean) {
    if (this.place.at === 'centre' || (this.place.at === 'bottom' && up !== false)) this.release()
  }

  private readonly wheel = (e: WheelEvent) => {
    if (e.deltaY !== 0) this.moved(e.deltaY < 0)
  }

  private readonly touch = () => this.moved()

  private readonly key = (e: KeyboardEvent) => {
    const up = UP.has(e.key) || (e.key === ' ' && e.shiftKey)
    if (up || DOWN.has(e.key) || e.key === ' ') this.moved(up)
  }

  private readonly down = () => (this.held = true)
  private readonly up = () => (this.held = false)

  private readonly scrolled = () => {
    if (this.held) this.moved()
    if (this.place.at === 'free') {
      this.settle()
      this.choose()
      const bottom = this.gap() <= 1
      if (bottom && !this.wasBottom && this.reaches) this.place = { at: 'bottom' }
      this.wasBottom = bottom
    }
    this.tell()
  }
}
