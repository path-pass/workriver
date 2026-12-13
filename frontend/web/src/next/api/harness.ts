// What a harness states, read by the page (docs/design/next/wire.md 3): these pass through the
// sidecar as the harness gave them, and a harness's upgrade changes them, so on the wire they
// are text or a JSON value (`wire.ts`), never a closed union. The page names what it
// understands here and draws a value it does not know as itself (its text, or the JSON as
// text), never throws. Each stays until the sidecar's frame types it (R1 for an approval's
// kind and form; no unit yet for an output row's kind and body).
import type { OutputItem } from './wire'

/** The ids workriver gives the options it knows (sidecar.md 5.5: an id says what its payload does). */
export type OptionId =
  | 'accept' | 'accept_session' | 'decline' | 'cancel' | 'amend_exec_policy' | 'amend_network_allow' | 'amend_network_deny'
  | 'grant_turn' | 'grant_session' | 'deny' | 'approve_retry'

/** The kinds of request the adapters raise today (Codex: command, file, permissions, question, denied; Claude: tool, question). */
export type ApprovalKind = 'command' | 'file' | 'permissions' | 'tool' | 'question' | 'denied'

const APPROVAL_KINDS: Record<ApprovalKind, true> = { command: true, file: true, permissions: true, tool: true, question: true, denied: true }

/**
 * An approval's kind as the page has a drawing of, or null for one it has none of: that one is
 * drawn as it came (its kind as the head, the request whole as text). Knowing a kind decides
 * only how it is drawn, never what may be answered.
 */
export function approvalKind(kind: string): ApprovalKind | null {
  return Object.hasOwn(APPROVAL_KINDS, kind) ? (kind as ApprovalKind) : null
}

/** A JSON value read as an object's fields: none for a value that is no object. */
export function fieldsOf(v: unknown): Record<string, unknown> {
  return v !== null && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, unknown>) : {}
}

/** A model's question as a flat form (sidecar.md 5.5): ids are the harness's, positions for Claude. */
export interface Question {
  id: string
  header?: string
  text: string
  options?: { label: string; description?: string }[]
  other: boolean
  multi?: boolean
}

const optional = (v: unknown, type: 'string' | 'boolean') => v === undefined || typeof v === type

/**
 * A question as the page draws it, or null for a value of another shape, or for one with no
 * way to be answered (no option and no free text): that form is shown as its JSON.
 */
function questionOf(v: unknown): Question | null {
  const q = fieldsOf(v)
  if (typeof q.id !== 'string' || typeof q.text !== 'string' || !optional(q.header, 'string') || !optional(q.other, 'boolean') || !optional(q.multi, 'boolean')) return null
  let options: Question['options']
  if (q.options !== undefined) {
    if (!Array.isArray(q.options)) return null
    options = []
    for (const o of q.options) {
      const f = fieldsOf(o)
      if (typeof f.label !== 'string' || !optional(f.description, 'string')) return null
      options.push(f.description === undefined ? { label: f.label } : { label: f.label, description: f.description as string })
    }
  }
  if (q.other !== true && (options === undefined || options.length === 0)) return null
  return { id: q.id, text: q.text, other: q.other === true, ...(q.header !== undefined && { header: q.header as string }), ...(options && { options }), ...(q.multi !== undefined && { multi: q.multi as boolean }) }
}

/** An approval's form (`Approval.form`, a JSON value on the wire). */
export interface Form {
  questions: Question[]
}

/**
 * An approval's form as the page draws it, every field it reads checked, or null for a value of
 * another shape: that one is shown as the JSON it is.
 */
export function formOf(v: unknown): Form | null {
  const qs = fieldsOf(v).questions
  if (!Array.isArray(qs)) return null
  const questions: Question[] = []
  for (const x of qs) {
    const q = questionOf(x)
    if (q === null) return null
    questions.push(q)
  }
  return { questions }
}

/** A form's answer as the page reads it (each question's id with the texts given), or null for another shape. */
export function formAnswerOf(v: unknown): Record<string, string[]> | null {
  if (v === null || typeof v !== 'object' || Array.isArray(v)) return null
  const out: Record<string, string[]> = {}
  for (const [k, x] of Object.entries(v)) {
    if (!Array.isArray(x) || !x.every(t => typeof t === 'string')) return null
    out[k] = x
  }
  return out
}

/** The kinds of an output's rows the page draws (sidecar.md 4.3); another is drawn as its own text. */
export type OutputKind =
  | 'launch' | 'state' | 'prompt' | 'message' | 'delta' | 'reasoning' | 'tool' | 'request' | 'settled' | 'turn'
  | 'unusable' | 'usable' | 'notice' | 'compacted' | 'stopped' | 'closed' | 'other' | 'frame'

/**
 * What a `delta` row's text is a piece of (sidecar.md 4.3 `of`): our own record, these four and
 * no other. Each producer's test reads this line (the sidecar crate's `testing::page_delta_of`).
 */
export type DeltaOf = 'message' | 'reasoning' | 'input' | 'output'

/** An output row with its body (sidecar.md 4.3). */
export type OutputRow = Extract<OutputItem, { body: unknown }>

/** An output row whose body is an object, as every kind's is: the body as it came, and its fields for the readers of known kinds. */
export type OutputRead = OutputRow & { fields: Record<string, unknown> }

/**
 * `x` with its body's fields beside it, or null for a body of another shape (no object): that
 * row is drawn as it came, its kind and its body's JSON, before any kind takes a field of it.
 */
export function outputRead(x: OutputRow): OutputRead | null {
  return x.body !== null && typeof x.body === 'object' && !Array.isArray(x.body) ? { ...x, fields: x.body as Record<string, unknown> } : null
}
