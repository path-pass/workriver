// What the user sent from one place and the list has not shown written yet (page.md 7.1, 15
// item 6). Sending never waits for an earlier message: each is drawn at once at the bottom
// from its draft, "not delivered", and replaced by the written row by its draft id. A post
// that gets no answer (the service cannot be reached) is held, "not sent yet", and sent again
// under the same draft id when the stream is back, so a lost answer never posts twice. A post
// refused stays with its refusal until the user sends it again or removes it.
import { useSyncExternalStore } from 'react'
import { SignedOut, Unreachable } from '../api/client'
import { post, type Post } from '../api/conversation'
import type { Message } from '../api/types'

export type Sending = 'sending' | 'sent' | 'held' | 'refused'

export interface Pending {
  post: Post
  /** The row drawn for it: the user's message, from the draft. */
  message: Message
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

  /** Draws `p` at once and posts it. */
  add(p: Post, message: Message) {
    this.set([...this.items, { post: p, message, state: 'sending' }])
    this.go(p.draft)
  }

  /** Posts again, under the same draft id: a held one, or a refused one the user sends again. */
  again(draft: string) {
    if (this.items.some(i => i.post.draft === draft && i.state !== 'sending' && i.state !== 'sent')) this.go(draft)
  }

  /** Every held post again (the stream is back). */
  release() {
    for (const i of this.items) if (i.state === 'held') this.go(i.post.draft)
  }

  remove(draft: string) {
    this.set(this.items.filter(i => i.post.draft !== draft))
  }

  /** The rows the list now shows written: their drafts are no longer drawn from here. */
  written(messages: readonly Message[]) {
    const drafts = new Set(messages.map(m => m.draft))
    if (this.items.some(i => drafts.has(i.post.draft))) this.set(this.items.filter(i => !drafts.has(i.post.draft)))
  }

  private go(draft: string) {
    this.patch(draft, { state: 'sending', error: undefined })
    const p = this.items.find(i => i.post.draft === draft)!.post
    this.send(p).then(
      () => this.patch(draft, { state: 'sent' }),
      error => this.patch(draft, error instanceof Unreachable || error instanceof SignedOut ? { state: 'held' } : { state: 'refused', error }),
    )
  }

  private patch(draft: string, to: Partial<Pending>) {
    if (this.items.some(i => i.post.draft === draft)) this.set(this.items.map(i => (i.post.draft === draft ? { ...i, ...to } : i)))
  }

  private set(items: readonly Pending[]) {
    this.items = items
    for (const f of this.heard) f()
  }
}

/** One outbox per conversation (a channel, or a thread of it), kept while its channel is shown. */
export class Outboxes {
  private readonly by = new Map<string, Outbox>()
  of(c: { project: string; intent?: string; root?: string }): Outbox {
    const key = `${c.intent ?? c.project}/${c.root ?? ''}`
    let o = this.by.get(key)
    if (o === undefined) this.by.set(key, (o = new Outbox()))
    return o
  }
  /** Every held post again (the stream is back). */
  release() {
    for (const o of this.by.values()) o.release()
  }
}

export function usePending(outbox: Outbox): readonly Pending[] {
  return useSyncExternalStore(outbox.subscribe, outbox.snapshot)
}
