// What the user sent and the list has not shown written yet (page.md 7.1, 15 item 6). Enter
// hands the box's text over at once: the item is drawn at the bottom from its draft, "not
// delivered", and replaced by the written row by its draft id; what it posts is made here when
// it is sent (the names in it resolved then, compose.ts). Sending never waits for an earlier
// message. A post that gets no answer (the service cannot be reached) is held, "not sent yet",
// and sent again under the same draft id when the stream is back, so a lost answer never posts
// twice; a refused one stays with its refusal. Either way its row offers "send again" and
// "remove". The outboxes are the page's (made where `Live` is, main.tsx): leaving a place loses
// nothing that is not written yet. A reload loses it, and nothing is stored for it (the user,
// 2026-12-10): while a post is held or sending, the page asks for the browser's own leave
// warning, registered only then.
import { createContext, useContext, useSyncExternalStore } from 'react'
import { SignedOut, Unreachable } from '../api/client'
import { post, type Post } from '../api/conversation'
import type { Message } from '../api/types'

export type Sending = 'sending' | 'sent' | 'held' | 'refused'

/** What Enter hands over: its draft id, the row drawn for it, and how its post is made when sent. */
export interface Outgoing {
  draft: string
  /** The row drawn for it: the user's message, from the draft. */
  message: Message
  /** The post, made when it is sent (its names resolved then). */
  post: () => Promise<Post>
}

export interface Pending extends Outgoing {
  state: Sending
  error?: unknown
}

/** The id of the row drawn for a draft: never a message's. */
export const pendingId = (draft: string) => `draft:${draft}`

export class Outbox {
  private items: readonly Pending[] = []
  private readonly heard = new Set<() => void>()

  constructor(private readonly send: (p: Post) => Promise<unknown> = post) {}

  readonly subscribe = (f: () => void) => {
    this.heard.add(f)
    return () => void this.heard.delete(f)
  }
  readonly snapshot = () => this.items

  /** Draws `o` at once and posts it. */
  add(o: Outgoing) {
    this.set([...this.items, { ...o, state: 'sending' }])
    this.go(o.draft)
  }

  /** Posts again, under the same draft id: a held one or a refused one the user sends again. */
  again(draft: string) {
    if (this.items.some(i => i.draft === draft && (i.state === 'held' || i.state === 'refused'))) this.go(draft)
  }

  /** Every held post again (the stream is back). */
  release() {
    for (const i of this.items) if (i.state === 'held') this.go(i.draft)
  }

  remove(draft: string) {
    this.set(this.items.filter(i => i.draft !== draft))
  }

  /** The rows the list now shows written: their drafts are no longer drawn from here. */
  written(messages: readonly Message[]) {
    const drafts = new Set(messages.map(m => m.draft))
    if (this.items.some(i => drafts.has(i.draft))) this.set(this.items.filter(i => !drafts.has(i.draft)))
  }

  private go(draft: string) {
    this.patch(draft, { state: 'sending', error: undefined })
    const item = this.items.find(i => i.draft === draft)!
    item.post().then(p => this.send(p)).then(
      () => this.patch(draft, { state: 'sent' }),
      error => this.patch(draft, error instanceof Unreachable || error instanceof SignedOut ? { state: 'held' } : { state: 'refused', error }),
    )
  }

  private patch(draft: string, to: Partial<Pending>) {
    if (this.items.some(i => i.draft === draft)) this.set(this.items.map(i => (i.draft === draft ? { ...i, ...to } : i)))
  }

  private set(items: readonly Pending[]) {
    this.items = items
    for (const f of this.heard) f()
  }
}

/** One outbox per conversation (a channel, or a thread of it), the page's. */
export class Outboxes {
  private readonly by = new Map<string, Outbox>()
  private warning = false

  constructor(private readonly send: (p: Post) => Promise<unknown> = post) {}

  of(c: { project: string; intent?: string; root?: string }): Outbox {
    const key = `${c.intent ?? c.project}/${c.root ?? ''}`
    let o = this.by.get(key)
    if (o === undefined) {
      this.by.set(key, (o = new Outbox(this.send)))
      o.subscribe(this.changed)
    }
    return o
  }

  /** The browser's leave warning while a post is held or sending, and only then. */
  private readonly changed = () => {
    const unsent = [...this.by.values()].some(o => o.snapshot().some(i => i.state === 'held' || i.state === 'sending'))
    if (unsent === this.warning) return
    this.warning = unsent
    if (unsent) window.addEventListener('beforeunload', warn)
    else window.removeEventListener('beforeunload', warn)
  }
  /** Every held post again (the stream is back). */
  release() {
    for (const o of this.by.values()) o.release()
  }
}

const warn = (e: BeforeUnloadEvent) => e.preventDefault()

export const OutboxesContext = createContext<Outboxes | null>(null)

export function useOutboxes(): Outboxes {
  const o = useContext(OutboxesContext)
  if (!o) throw new Error('no Outboxes: the page is put together in main.tsx')
  return o
}

export function usePending(outbox: Outbox): readonly Pending[] {
  return useSyncExternalStore(outbox.subscribe, outbox.snapshot)
}
