// The records as the API answers them (crates/workriver/src/http/wire.rs). A response is a
// base and named additions (page.md 21.2 rule 1): an addition the caller may not read, or
// that no slice has built yet, is absent, so every addition here is optional.

export interface Model {
  harness: string
  model: string | null
}

export interface Project {
  id: string
  title: string
  state: 'open' | 'archived'
  manager: Model
  lead: Model
}

export type Source = { kind: 'remote'; url: string } | { kind: 'local'; path: string; machine: string }

export interface Repository {
  id: string
  project: string
  name: string
  source: Source
  state: 'active' | 'removed'
}

export interface Harness {
  harness: string
  installed: boolean
  version: string | null
  models: string[] | null
}

export interface Machine {
  id: string
  name: string
  state: 'active' | 'removed'
  harnesses: Harness[]
}

export type IntentState = 'draft' | 'delegated' | 'done' | 'abandoned'

/** An intent's size (decision 130): shown, read by no rule. */
export type Size = 'S' | 'M' | 'L'

export interface Intent {
  id: string
  project: string
  no: number
  title: string
  goal: string
  state: IntentState
  rank: number
  size: Size | null
  machine: string | null
  brief: string | null
  lead: Model
  supersedes: string | null
  split_from: string | null
  close_note: string | null
}

export type TeamState = 'starting' | 'working' | 'finished' | 'stopped' | 'failed'

export interface Team {
  id: string
  intent: string
  machine: string
  state: TeamState
  lead: string | null
  tried: number
  fail_reason: string | null
  handoff: string | null
}

export interface Line {
  id: string
  intent: string
  no: number
  title: string
  repository: string | null
  branch: string | null
  state: 'open' | 'closed' | 'dropped'
  /** A closed line's handoff: a message. */
  handoff: string | null
}

export type AgentState = 'starting' | 'idle' | 'working' | 'blocked' | 'lost' | 'stopped' | 'closed'
export type Role = 'manager' | 'teamlead' | 'worker'

export interface Agent {
  id: string
  /** None for a teamlead never started (data.md 6.1). */
  machine: string | null
  project: string
  intent: string | null
  role: Role
  name: string
  /** None for a role never started. */
  harness: string | null
  model: string | null
  generation: number
  turn: number | null
  state: AgentState
  state_since_ms: number
  /** That its harness cannot be used now, why and since when: a fact beside the state (runtime.md 6). */
  unusable_reason: 'quota' | 'sign_in' | null
  unusable_since_ms: number | null
  /** None for a role never started. */
  started_by: { kind: 'user' } | { kind: 'agent'; agent: string } | { kind: 'workriver' } | null
  start_error: string | null
  /** A blind worker's one task (R8): it sees only that task's thread. */
  blind?: string | null
}

/** A merge request of a line as the page reads it (R9): never its queue or its turn. */
export interface MergeRequest {
  id: string
  line: string
  branch: string
  head_sha: string
  state: 'requested' | 'withdrawn'
  result: { outcome: { merged: { sha: string } } | { failed: { note: string | null } } } | null
}

/** `GET /api/intents/{id}`: the intent, and its team, lines and merge requests as additions. */
export interface IntentParts {
  intent: Intent
  team?: Team | null
  lines?: Line[]
  merge_requests?: MergeRequest[]
  /** Its tasks counted by state (R7): each state it has. */
  task_counts?: Partial<Record<TaskState, number>>
}

export type TaskKind = 'implement' | 'review' | 'gate' | 'research'
/** A gate's are `todo`, `waiting`, `answered`, `dropped`. */
export type TaskState = 'todo' | 'doing' | 'delivered' | 'dropped' | 'waiting' | 'answered'

/** A task as `GET /api/intents/{id}/tasks` gives it (R7): what the flow draws of it. */
export interface Task {
  id: string
  intent: string
  /** Its number in its intent, counted from 1: the page draws it as `i14#5`. */
  no: number
  line: string | null
  kind: TaskKind
  title: string
  state: TaskState
  agent: string | null
  blind: boolean
  /** The tasks it comes after. */
  after: string[]
}

/** `GET /api/session`. */
export interface SessionInfo {
  user: boolean
  machine: { id: string; name: string | null }
  version: string
}

/** A message as a page of chat gives it (R14): what the message itself holds. */
export interface Message {
  id: string
  project: string
  place: { channel: { kind: 'project' | 'intent'; id: string }; root: string | null }
  author: { kind: 'user' } | { kind: 'agent'; agent: string } | { kind: 'system' }
  kind: 'text' | 'system'
  /** A long text (over 4 KB) comes as its beginning, `long` set. */
  text: string
  long: boolean
  record: { kind: string; id: string } | null
  recipient: string | null
  created_at: string
  /** Its place in the conversation's order, given when it was written. */
  pos: number
  /** A root's count of replies. */
  replies?: number | null
  /** The page's draft id it was posted under (page.md P5), by which the page replaces what it
   * drew at send. */
  draft: string | null
  /** Its files, in the order posted (R16, by the message's own right). */
  attachments: Attachment[]
  /** Its delivery as section 9's words, as codes (R24: the user's alone). */
  delivery?: Said
}

/** A file of a message: its row. Its bytes are read by `attachments/{id}` when shown. */
export interface Attachment {
  id: string
  name: string
  mime: string
  size: number
}

/** Section 9's words, one per state of a delivery (views/said.rs `Word`). */
export type Word = 'not_delivered' | 'not_delivered_ended' | 'in_progress' | 'took_effect' | 'did_not_take_effect' | 'cannot_be_confirmed' | 'taken_back'

/** What stands beside the words, the first that holds (section 9). */
export type Beside =
  | { kind: 'agent'; state: AgentState; started: boolean }
  | { kind: 'unusable'; reason: string; since_ms: number }
  | { kind: 'place'; place: number }

/** What a delivery says on the page (page.md section 9), as codes: the dictionaries hold the words. */
export interface Said {
  kind: 'message' | 'answer' | 'stop' | 'close'
  /** The agent it is delivered to. */
  agent: string
  word: Word
  /** A `not_done`'s reason, as the sidecar stated it. */
  reason: string | null
  beside: Beside | null
  /** Since when it waits, is in progress, or (cannot be confirmed) since when it was begun. */
  since: string | null
  /** On the user's own message: "take back" offered, asked, or asked too late. */
  take_back: 'offered' | 'asked' | 'too_late' | null
}

/** What an id in a page's texts names (page.md 3.4): its page name and title, or not here. */
export type Named =
  | { kind: 'intent'; name: string; title: string; earlier: boolean }
  | { kind: 'task'; name: string; title: string; intent: string; earlier: boolean }
  | { kind: 'agent'; name: string }
  | { kind: 'not_here' }

/** The names of the ids in a list of messages' texts, by id; absent for a reader who gets none. */
export type Names = Record<string, Named>

/** A typed name as it resolved now in a project (`GET /api/names`). */
export type Resolved = { name: string; kind: 'intent' | 'task'; id: string; title: string } | { name: string; kind: 'not_here' }

/** A check run on a task's work (R7). */
export interface Evidence {
  id: string
  task: string
  by: string
  command: string
  result: string
}

/** A thread's head: a task's facts as `GET /api/tasks/{id}` gives them (R7). */
export interface TaskDetail extends Omit<Task, 'after'> {
  text: string
  thread_root: string
  reviews: string | null
  reviewed_sha: string | null
  /** What it was started with, and what the harness reported it ran. */
  asked: Model | null
  ran_model: string | null
  after: string[]
  delivery_note: string | null
  evidence: Evidence[]
}

/**
 * `GET /api/chat`: a page of a conversation, oldest first (page.md 21.2 rule 4). `older`
 * while more remains back; `newer` while more remains on; `upto`, always, where the page was
 * read up to forward.
 */
export interface ChatPage {
  messages: Message[]
  names?: Names
  upto: string
  older?: string
  newer?: string
}
