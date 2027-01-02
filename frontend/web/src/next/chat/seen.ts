// What counts as read (page.md 7.1, W24). The read position is one `upto` per place, and
// moving it marks every earlier message to the user there as read; so the page moves it only
// up to the last message to the user below which every one of the user's unread messages in
// that place has been on screen. A message has been on screen when its whole row was inside the
// list's visible box (a row taller than the box: its top edge) while the page's window was in
// front (lib/front.ts); as it comes to the front, the rows are observed again, and what is on screen
// then counts at once: what was last observed may be of before (a covered window's page is not
// drawn, and an observer tells late). Each is observed as the rule names it: the row, whole (rows
// are whole pixels: no tolerance), and
// its top edge, a mark of no height at the row's top, which crosses the box's edges as the top
// does (a ratio of a row more than four times the box's height crosses no threshold then).
import { markRead } from '../api/conversation'
import type { Conversation } from '../api/calls'
import type { Message } from '../api/messages'
import { inFront } from '../lib/front'

/** The `pos` the place may be read up to: the last of the unread (by `pos`) before the first not seen; null: none. */
export function readUpTo(unread: readonly Message[], seen: ReadonlySet<string>): number | null {
  let upto: number | null = null
  for (const m of [...unread].sort((a, b) => a.pos - b.pos)) {
    if (!seen.has(m.id)) break
    upto = m.pos
  }
  return upto
}

/** What the row's last entry says of it. */
type RowEntry = Pick<IntersectionObserverEntry, 'isIntersecting' | 'intersectionRatio' | 'boundingClientRect' | 'rootBounds'>

/** Whether a row is on screen: by its entry, whole inside the visible box; taller than the box (`list`: the height of the one inside it), with its top edge inside (`top`). */
export function onScreen(row: RowEntry, top: boolean, list = Infinity): boolean {
  if (!row.isIntersecting || row.rootBounds === null) return false
  return row.intersectionRatio === 1 || (row.boundingClientRect.height > Math.min(row.rootBounds.height, list) && top)
}

/** What a row has to be inside to be seen: its list; on the page of one thing (answer/Page.tsx), which scrolls around that list, the page. */
const boxOf = (row: Element) => row.closest('[data-answer-page]') ?? row.closest('[data-conversation-list]')

/** One conversation's rows to the user, watched; its read position moved as they are seen. */
export class Seen {
  private io: IntersectionObserver | null = null
  private root: Element | null = null
  /** The rows and their top edges watched, by element. */
  private readonly ids = new Map<Element, { id: string; row: Element; top: Element }>()
  /** The last entry of each row, and whether its top edge is inside the box, by id. */
  private readonly rows = new Map<string, RowEntry>()
  private readonly tops = new Set<string>()
  /** Rows on screen now, seen or not (another window may be in front). */
  private readonly now = new Set<string>()
  private unread: readonly Message[] = []
  private sent = -1
  private asking = false

  constructor(
    private readonly place: Conversation,
    private readonly failed: (e: unknown) => void,
    private readonly mark: (c: Conversation, upto: number) => Promise<unknown> = markRead,
    /** What was seen; one set for every view of a place. */
    private readonly seen = new Set<string>(),
  ) {}

  /** Watches while the conversation is drawn: its rows, and the page's window coming to the front. */
  open() {
    document.addEventListener('visibilitychange', this.anew)
    window.addEventListener('focus', this.anew)
    for (const row of this.ids.keys()) this.observe(row)
  }

  /** Watches a row to the user and its top edge; the returned function stops. */
  watch(row: Element, top: Element, id: string): () => void {
    const w = { id, row, top }
    this.ids.set(row, w)
    this.ids.set(top, w)
    this.observe(row)
    return () => {
      this.ids.delete(row)
      this.ids.delete(top)
      this.io?.unobserve(row)
      this.io?.unobserve(top)
      this.rows.delete(id)
      this.tops.delete(id)
      this.now.delete(id)
    }
  }

  private observe(row: Element) {
    // A list drawn anew has a new box.
    const root = boxOf(row)
    if (this.io === null || root !== this.root) {
      this.io?.disconnect()
      this.root = root
      // One that was replaced may still have something to say: of before.
      const io: IntersectionObserver = new IntersectionObserver(entries => this.io === io && this.saw(entries), { root, threshold: [0, 1] })
      this.io = io
      for (const e of this.ids.keys()) if (boxOf(e) === root) this.io.observe(e)
    } else {
      const w = this.ids.get(row)!
      this.io.observe(w.row)
      this.io.observe(w.top)
    }
  }

  /** The user's unread messages in this place, as last read. */
  setUnread(unread: readonly Message[]) {
    this.unread = unread
    this.move()
  }

  /** Moves the read position again (after a failed mark). */
  retry() {
    this.move()
  }

  close() {
    this.io?.disconnect()
    this.io = null
    document.removeEventListener('visibilitychange', this.anew)
    window.removeEventListener('focus', this.anew)
  }

  private readonly saw = (entries: IntersectionObserverEntry[]) => {
    for (const e of entries) {
      const w = this.ids.get(e.target)
      if (w === undefined) continue
      if (e.target === w.row) this.rows.set(w.id, e)
      else if (e.isIntersecting) this.tops.add(w.id)
      else this.tops.delete(w.id)
      const row = this.rows.get(w.id)
      if (row !== undefined && onScreen(row, this.tops.has(w.id), w.row.closest('[data-conversation-list]')?.clientHeight || undefined)) this.now.add(w.id)
      else this.now.delete(w.id)
    }
    if (!inFront()) return
    for (const id of this.now) this.seen.add(id)
    this.move()
  }

  /** The window came to the front: where each row is now is asked again, and answered to `saw`. */
  private readonly anew = () => {
    if (!inFront()) return
    this.io?.disconnect()
    this.io = null
    this.rows.clear()
    this.tops.clear()
    this.now.clear()
    for (const row of this.ids.keys()) this.observe(row)
  }

  private move() {
    const upto = readUpTo(this.unread, this.seen)
    if (upto === null || upto <= this.sent || this.asking) return
    this.asking = true
    this.mark(this.place, upto).then(
      () => {
        this.sent = Math.max(this.sent, upto)
        this.asking = false
        this.move()
      },
      e => {
        this.asking = false
        this.failed(e)
      },
    )
  }
}
