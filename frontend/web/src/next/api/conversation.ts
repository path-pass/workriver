// The conversation's writes that are not one at a time (page.md 7.1): a post never waits for
// an earlier one ("Sending never waits for an earlier message: the box is free again at once"),
// and the read position moves as the page reads, not by a press. Every other write of the user
// is `calls.ts`'s, each run one at a time (act.ts).
import { http, type Receipt } from './client'
import type { Conversation } from './calls'
import type { MarkIn, Marked, MessageOne, PostIn } from './wire'

/** A post (page.md 14.2): its place, at most one recipient (`manager`, `teamlead`, `agent:<id>`), its text, the page's draft id. */
export interface Post {
  to: Conversation
  recipient?: string
  text: string
  draft: string
  files: File[]
}

/** W22, with its files (W32) as `multipart/form-data`; the message as the user reads it now. */
export const post = (p: Post): Promise<Receipt<MessageOne>> => {
  const body: PostIn = { place: `${p.to.channel}:${p.to.id}`, root: p.to.root ?? null, to: p.recipient ?? null, text: p.text, draft: p.draft }
  if (p.files.length === 0) return http().post('/api/chat/post', body)
  const form = new FormData()
  form.append('post', JSON.stringify(body))
  for (const f of p.files) form.append('file', f, f.name)
  return http().postForm('/api/chat/post', form)
}

/** W24: the conversation read up to `upto` (a `pos`); a position never moves back. */
export const markRead = (c: Conversation, upto: number) =>
  http().post<Marked>('/api/chat/read', { place: `${c.channel}:${c.id}`, root: c.root, upto } satisfies MarkIn)

