// What counts as read (page.md 7.1, W24). The read position is one `upto` per place, and
// moving it marks every earlier message to the user there as read; so the page moves it only
// up to the last message to the user below which every one of the user's unread messages in
// that place has been on screen. A message has been on screen when its whole row was inside the
// list's visible box (a row taller than the box: its top) while the page was visible.
import { markRead } from '../api/conversation'
import type { Conversation } from '../api/calls'
import type { Message } from '../api/types'

/** The `pos` the place may be read up to: the last of the unread (by `pos`) before the first not seen; null: none. */
export function readUpTo(unread: readonly Message[], seen: ReadonlySet<string>): number | null {
  let upto: number | null = null
  for (const m of [...unread].sort((a, b) => a.pos - b.pos)) {
    if (!seen.has(m.id)) break
    upto = m.pos
  }
  return upto
}

/** Whether a row is on screen by its entry: whole inside the visible box, or a taller row's top. */
export function onScreen(e: Pick<IntersectionObserverEntry, 'isIntersecting' | 'intersectionRatio' | 'boundingClientRect' | 'rootBounds'>): boolean {
  if (!e.isIntersecting || e.rootBounds === null) return false
  const row = e.boundingClientRect
  const box = e.rootBounds
  if (row.height <= box.height) return e.intersectionRatio >= 0.99
  return row.top >= box.top && row.top < box.bottom
}

/** One conversation's rows to the user, watched; its read position moved as they are seen. */
export class Seen {
  private io: IntersectionObserver | null = null
  private root: Element | null = null
  /** The rows watched, by element. */
  private readonly ids = new Map<Element, string>()
  /** Rows on screen now, seen or not (the page may be hidden). */
  private readonly now = new Set<string>()
  private readonly seen = new Set<string>()
  private unread: readonly Message[] = []
  private sent = -1
  private asking = false

  constructor(
    private readonly place: Conversation,
    private readonly failed: (e: unknown) => void,
    private readonly mark: (c: Conversation, upto: number) => Promise<unknown> = markRead,
  ) {}

  /** Watches while the conversation is drawn: its rows, and the page shown again. */
  open() {
    document.addEventListener('visibilitychange', this.shown)
    for (const row of this.ids.keys()) this.observe(row)
  }

  /** Watches a row to the user; the returned function stops. */
  watch(row: Element, id: string): () => void {
    this.ids.set(row, id)
    this.observe(row)
    return () => {
      this.ids.delete(row)
      this.io?.unobserve(row)
      this.now.delete(id)
    }
  }

  private observe(row: Element) {
    // The visible box is the list's own; a list drawn anew has a new one.
    const root = row.closest('[data-conversation-list]')
    if (this.io === null || root !== this.root) {
      this.io?.disconnect()
      this.root = root
      this.io = new IntersectionObserver(this.saw, { root, threshold: [0, 0.25, 0.5, 0.75, 0.99, 1] })
      for (const r of this.ids.keys()) if (r !== row && r.closest('[data-conversation-list]') === root) this.io.observe(r)
    }
    this.io.observe(row)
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
    document.removeEventListener('visibilitychange', this.shown)
  }

  private readonly saw = (entries: IntersectionObserverEntry[]) => {
    for (const e of entries) {
      const id = this.ids.get(e.target)
      if (id === undefined) continue
      if (onScreen(e)) this.now.add(id)
      else this.now.delete(id)
    }
    this.shown()
  }

  private readonly shown = () => {
    if (document.visibilityState !== 'visible') return
    for (const id of this.now) this.seen.add(id)
    this.move()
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
