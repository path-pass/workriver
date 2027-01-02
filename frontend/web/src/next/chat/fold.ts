// What a conversation's list draws of the messages it holds (page.md 7.1): the messages between
// agents are folded, each run of them one quiet line in its place, unless the switch shows them.
// A message is between agents when its recipient is an agent and its author is not the user
// (chat.md 3.4, `Message::between_agents`): what the user wrote, what is to the user and what is
// to nobody is always drawn.
import type { Message } from '../api/messages'
import type { Page } from './list'

export function betweenAgents(m: Message): boolean {
  return m.author.kind !== 'user' && m.recipient !== null && m.recipient !== 'human'
}

/** An agent's word to the user; a question's card names no recipient. */
export const toUser = (m: Message) => m.author.kind === 'agent' && (m.recipient === 'human' || m.record?.kind === 'question')

/** A run of folded messages, drawn as one line. */
export interface Fold {
  id: string
  folded: string[]
  /** It reaches an end of what is read, and more remains there: there may be more of it. */
  more: boolean
}

export type Drawn = Message | Fold
export const isFold = (r: Drawn): r is Fold => 'folded' in r

export interface Folding {
  /** The switch: every message is drawn. */
  all: boolean
  /** The runs opened here, by their messages' ids. */
  opened: ReadonlySet<string>
  /** The message the address names. */
  at?: string
  /** The thread's root, when the list is a thread's. */
  root?: string
  /** The thread has a head that says what a task's own first message says. */
  headed: boolean
}

/** The rows of `pages` and how many each page has; a run's line is of the page of its last message. */
export function fold(pages: readonly Page[], end: boolean, f: Folding): { rows: Drawn[]; sizes: number[] } {
  const rows: Drawn[] = []
  const sizes = pages.map(() => 0)
  // The run being gathered, and the page of its last message.
  let run: string[] = []
  let of = 0
  let first = true
  // Named by the message after it: a page put above the run, or one more in it, leaves the line as it is.
  const close = (next: string, more: boolean) => {
    if (run.length === 0) return
    rows.push({ id: `folded:${next}`, folded: run, more: more || (first && pages[0]!.older !== undefined) })
    sizes[of]! += 1
    run = []
    first = false
  }
  pages.forEach((p, k) => {
    for (const m of p.items) {
      const root = m.id === f.root
      if (m.id !== f.at && root && f.headed && m.record?.kind === 'task') continue
      // Of a delivery of several texts, the card to the teamlead alone; the others have no recipient.
      if (m.id !== f.at && m.record?.kind === 'delivered' && m.recipient === null) continue
      // With replies that are shown, a root keeps its place: it is the way to them.
      if (!f.all && betweenAgents(m) && !root && m.id !== f.at && !f.opened.has(m.id) && !m.replies_shown) {
        run.push(m.id)
        of = k
        continue
      }
      close(m.id, false)
      rows.push(m)
      sizes[k]! += 1
      first = false
    }
  })
  close('end', !end)
  return { rows, sizes }
}
