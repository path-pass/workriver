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

/** An approval's kind as the page understands it, or null for one it does not know (drawn as its own text). */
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

/** An approval's form (`Approval.form`, a JSON value on the wire). */
export interface Form {
  questions: Question[]
}

/** An approval's form as the page draws it, or null for a value that is none. */
export function formOf(v: unknown): Form | null {
  return Array.isArray(fieldsOf(v).questions) ? (v as Form) : null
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

/** An output row with its body (sidecar.md 4.3), its body read as an object's fields. */
export type OutputRead = Extract<OutputItem, { body: unknown }> & { body: Record<string, unknown> }

/** `x` with its body read as an object's fields: itself when it is one (a row's body always is). */
export function outputRead(x: Extract<OutputItem, { body: unknown }>): OutputRead {
  return (x.body !== null && typeof x.body === 'object' && !Array.isArray(x.body) ? x : { ...x, body: {} }) as OutputRead
}
