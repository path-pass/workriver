// What the user sent and the list has not shown written yet (page.md 7.1, 15 item 6). Sending
// hands the box's text over at once: the item is drawn at the bottom from its draft, "not
// delivered", and replaced by the written row by its draft id (an answer in a question's card, by
// the message its own receipt names: another window may have answered under the same draft); what it posts is made here when
// it is sent (the names in it resolved then, compose.ts). The box never waits for an earlier
// message; the posts of the whole page, of every conversation and recipient, go to the service
// one at a time, in the order sent (`Turns`), each once the one before is settled: answered,
// or shown written by the list, whichever is first. So they are written in the order sent (7.1).
// One held or refused keeps its state and the ones after it go on. A post that gets no answer (the service cannot be reached) is held, "not sent yet",
// and sent again under the same draft id when the stream is back, so a lost answer never posts
// twice; a refused one stays with its refusal. Either way its row offers "send again" and
// "remove". An answer whose question no longer waits for it is let go: sent again it would never
// arrive, its card says what stands, and its words are in the card's draft (opened.ts). The outboxes are the page's (made where `Live` is, main.tsx): leaving a place loses
// nothing that is not written yet. A reload loses it, and nothing is stored for it (the user,
// 2026-12-10): while a post is held or sending, the page asks for the browser's own leave
// warning, registered only then. The files attached to a message that is not sent are kept here
// too, by their draft: the text outlives a reload (Composer.tsx), they do not, so the warning is
// there for them as well.
import { createContext, useContext, useSyncExternalStore } from 'react'
import { notRead, Refused, SignedOut, Unreachable } from '../api/client'
import { post, type Post } from '../api/conversation'
import type { Message } from '../api/messages'

/** What its row shows: its draft id and the row drawn for it. */
interface Shown {
  draft: string
  /** The row drawn for it: the user's message, from the draft. */
  message: Message
  /** An answer in a question's card: only the message its own receipt names is it, as another window may answer under the same draft. Told that message's id, whichever post it was. */
  byReceipt?: (id: string) => void
}

/** What sending hands over: what its row shows, and how its post is made when sent. */
export interface Outgoing extends Shown {
  /** The post, made when it is sent (its names resolved then). */
  post: () => Promise<Post>
}

/** An item: one not sent keeps how its post is made; a sent one only what its row shows, and the message its receipt names. */
export type Pending = (Outgoing & { state: 'sending' | 'held' | 'refused'; error?: unknown }) | (Shown & { state: 'sent'; id?: string })

/** The message of `messages` that `p` was written as, if it is among them. */
export const writtenAs = (p: Pending, messages: readonly Message[]) =>
  messages.find(m => (p.byReceipt ? p.state === 'sent' && p.id === m.id : p.draft === m.draft))

const shownOf = ({ draft, message, byReceipt }: Shown): Shown => ({ draft, message, ...(byReceipt && { byReceipt }) })

/**
 * Whether `pending` holds a draft `before` did not (one sent since), and the drafts the next is
 * compared with: those pending now (one written leaves the outbox, and is not kept).
 */
export function sentSince(before: ReadonlySet<string>, pending: readonly Pending[]): { fresh: boolean; now: Set<string> } {
  return { fresh: pending.some(p => !before.has(p.draft)), now: new Set(pending.map(p => p.draft)) }
}

/** The id of the row drawn for a draft: never a message's. */
export const pendingId = (draft: string) => `draft:${draft}`

/** The message drawn at once from the draft, "not delivered", until the written row replaces it. */
export function drawn(place: { project: string; intent?: string; root?: string }, text: string, to: string, draft: string): Message {
  return {
    id: pendingId(draft),
    project: place.project,
    place: { channel: place.intent ? { kind: 'intent', id: place.intent } : { kind: 'project', id: place.project }, root: place.root ?? null },
    author: { kind: 'user' },
    kind: 'text',
    text,
    long: false,
    record: null,
    recipient: to,
    created_at: new Date().toISOString(),
    pos: 0,
    replies: null,
    replies_shown: null,
    draft,
    attachments: [],
    delivery: { kind: 'message', agent: '', word: 'not_delivered', reason: null, beside: null, since: null, take_back: null },
  }
}

/** The page's one queue of posts: each runs once the one asked for before it is settled. */
export class Turns {
  private last: Promise<void> = Promise.resolve()

  /** Runs `post` after every post asked for before it; `post` never fails. */
  add(post: () => Promise<void>) {
    this.last = this.last.then(post)
  }
}

/** Both receipts name the written message, even if the read after the write failed. */
async function sendPost(p: Post) {
  const r = await post(p)
  return notRead(r) ? r.written.message : r.message.id
}

export class Outbox {
  private items: readonly Pending[] = []
  private readonly heard = new Set<() => void>()
  /** The post at its turn and not settled yet, by draft: what settles it. */
  private readonly settling = new Map<string, (id?: unknown) => void>()

  constructor(
    private readonly send: (p: Post) => Promise<unknown> = sendPost,
    private readonly turns: Turns = new Turns(),
  ) {}

  readonly subscribe = (f: () => void) => {
    this.heard.add(f)
    return () => void this.heard.delete(f)
  }
  readonly snapshot = () => this.items

  /** Draws `o` at once and posts it. */
  add(o: Outgoing, written?: (id: string) => void) {
    this.set([...this.items, { ...o, state: 'sending' }])
    this.go(o, written)
  }

  /** Posts again, under the same draft id: a held one or a refused one the user sends again. */
  again(draft: string) {
    const i = this.items.find(i => i.draft === draft)
    if (i?.state === 'held' || i?.state === 'refused') this.go(i)
  }

  /** Every held post again (the stream is back). */
  release() {
    for (const i of this.items) if (i.state === 'held') this.go(i)
  }

  remove(draft: string) {
    this.set(this.items.filter(i => i.draft !== draft))
  }

  /** The rows the list now shows written: what was written as one of them is no longer drawn from
   *  here, and its post is settled, its answer come or not. */
  written(messages: readonly Message[]) {
    const as = new Map(this.items.flatMap(i => {
      const m = writtenAs(i, messages)
      return m ? [[i, m.id] as const] : []
    }))
    if (as.size === 0) return
    this.set(this.items.filter(i => !as.has(i)))
    for (const [i, id] of as) this.settle(i.draft, id)
  }

  /** Sends `o` after every post of the page asked for before it; at the success, what made its
   *  post is let go (the row keeps what it shows). */
  private go(o: Outgoing, written?: (id: string) => void) {
    this.put({ ...shownOf(o), post: o.post, state: 'sending' })
    this.turns.add(() => this.post(o.draft, written))
  }

  /** Makes and sends the post of `draft`, at its turn, if it is still there to be sent (one
   *  removed or shown written before its turn is not); ends when it is settled. Never fails:
   *  its end is the item's state. */
  private post(draft: string, written?: (id: string) => void): Promise<void> {
    const i = this.items.find(i => i.draft === draft)
    if (i === undefined || i.state !== 'sending') return Promise.resolve()
    const { post } = i
    const shown = shownOf(i)
    const settled = new Promise<void>(ok => {
      this.settling.set(draft, id => {
        ok()
        if (typeof id === 'string') written?.(id)
      })
    })
    void (async () => {
      let id: unknown
      try {
        id = await this.send(await post())
        if (typeof id === 'string') shown.byReceipt?.(id)
        this.put({ ...shown, state: 'sent', ...(typeof id === 'string' && { id }) })
      } catch (error) {
        if (shown.byReceipt && error instanceof Refused && error.refusal.code.startsWith('inputs.question_')) this.remove(draft)
        else this.put(error instanceof Unreachable || error instanceof SignedOut ? { ...shown, post, state: 'held' } : { ...shown, post, state: 'refused', error })
      }
      this.settle(draft, id)
    })()
    return settled
  }

  /** Ends the turn of `draft`'s post, once: its answer, or the list showing it written. */
  private settle(draft: string, id?: unknown) {
    const ok = this.settling.get(draft)
    this.settling.delete(draft)
    ok?.(id)
  }

  /** Replaces the item of its draft, while it is there (a removed one stays removed). */
  private put(item: Pending) {
    if (this.items.some(i => i.draft === item.draft)) this.set(this.items.map(i => (i.draft === item.draft ? item : i)))
  }

  private set(items: readonly Pending[]) {
    this.items = items
    for (const f of this.heard) f()
  }
}

const NO_FILES: readonly File[] = []

/** One outbox per conversation (a channel, or a thread of it), the page's, all posting through
 *  the page's one queue. */
export class Outboxes {
  private readonly by = new Map<string, Outbox>()
  private readonly turns = new Turns()
  private readonly heard = new Set<() => void>()
  private readonly attached = new Map<string, readonly File[]>()
  private warning = false

  constructor(private readonly send: (p: Post) => Promise<unknown> = sendPost) {}

  of(c: { project: string; intent?: string; root?: string }): Outbox {
    const key = `${c.intent ?? c.project}/${c.root ?? ''}`
    let o = this.by.get(key)
    if (o === undefined) {
      this.by.set(key, (o = new Outbox(this.send, this.turns)))
      o.subscribe(this.changed)
    }
    return o
  }

  readonly subscribe = (f: () => void) => {
    this.heard.add(f)
    return () => void this.heard.delete(f)
  }
  /** The drafts of the answers in questions' cards that were not refused: a text, alike while they are the same. */
  readonly answers = () => [...this.by.values()].flatMap(o => o.snapshot().flatMap(i => (i.byReceipt && i.state !== 'refused' ? [i.draft] : []))).join(' ')

  /** The files attached to the draft `key`. */
  readonly files = (key: string) => this.attached.get(key) ?? NO_FILES
  attach(key: string, files: readonly File[]) {
    if (files.length > 0) this.attached.set(key, files)
    else this.attached.delete(key)
    this.changed()
  }

  /** The browser's leave warning while a post is held or sending, or files are attached, and only then. */
  private readonly changed = () => {
    for (const f of this.heard) f()
    const unsent = this.attached.size > 0 || [...this.by.values()].some(o => o.snapshot().some(i => i.state === 'held' || i.state === 'sending'))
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
