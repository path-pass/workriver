// The conversation's writes that are not one at a time (page.md 7.1): a post never waits for
// an earlier one ("Sending never waits for an earlier message: the box is free again at once"),
// and the read position moves as the page reads, not by a press. A gate's answer and a finding's
// decision, and a task's drop, go three seconds after their press, whatever is open then, one of a gate, a finding or a task at a time (intents/detail/answers.ts, decisions.ts). An addition goes at
// once, one of a target at a time (decisions.ts). Every other write of the user
// is `calls.ts`'s, each run one at a time (act.ts).
import { http, withFiles, type Receipt } from './client'
import type { Conversation } from './calls'
import { shownOne, type MessageOne } from './messages'
import type { DecideIn, FindingNow, GateAnswered, GateIn, MarkIn, Marked, MessageOne as Sent, PostIn, TaskDropIn, TaskNow } from './wire'

const enc = encodeURIComponent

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
  const sent: Promise<Receipt<Sent>> = p.files.length === 0 ? http().post('/api/chat/post', body) : http().postForm('/api/chat/post', withFiles('post', body, p.files))
  return sent.then(r => shownOne(r))
}

/** W24: the conversation read up to `upto` (a `pos`); a position never moves back. */
export const markRead = (c: Conversation, upto: number) =>
  http().post<Marked>('/api/chat/read', { place: `${c.channel}:${c.id}`, root: c.root, upto } satisfies MarkIn)

/** W36: the user's decision on a finding, or their change of one. */
export const decideFinding = (finding: string, d: DecideIn): Promise<Receipt<FindingNow>> => http().post(`/api/findings/${enc(finding)}/decide`, d)

/** W38: a task the user no longer needs, with why. */
export const dropTask = (task: string, reason: string): Promise<Receipt<TaskNow>> => http().post(`/api/tasks/${enc(task)}/drop`, { reason } satisfies TaskDropIn)

/** W39: the user adds to what a task asks, or to a finding, with files. */
export const addToTask = (task: string, text: string, files: File[]): Promise<Receipt<TaskNow>> => http().postForm(`/api/tasks/${enc(task)}/notes`, withFiles('notes', { text }, files))
export const addToFinding = (finding: string, text: string, files: File[]): Promise<Receipt<FindingNow>> => http().postForm(`/api/findings/${enc(finding)}/notes`, withFiles('notes', { text }, files))

/** W26: the gate answered, with its files (W32): the answer with its receipt (not accepted is a receipt, not a refusal) and the gate as read now. */
export const answerGate = (task: string, v: GateIn, files: File[]): Promise<Receipt<GateAnswered>> => {
  const path = `/api/tasks/${enc(task)}/answer`
  return files.length === 0 ? http().post(path, v) : http().postForm(path, withFiles('answer', v, files))
}
