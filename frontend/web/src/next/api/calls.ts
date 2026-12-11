// The calls of the page (page.md 14.1, 14.2; 21.2's A1 row), each one request (a list whole:
// services.md 4.3). One POST per act of the user, naming the exact target.
import { http, type Receipt } from './client'
import { withQuery } from './pages'
import type { Agent, Approval, ChatPage, GateAnswer, Intent, IntentParts, LineDiff, ListedProject, LineWhole, Listed, Load, Machine, MachineProcesses, Message, ProjectMergeRequest, Model, Names, Needs, OutputItem, OutputPage, Processes, Project, Repository, RequestWhole, Resolved, SessionInfo, Size, Source, Sweep, Task, TaskDetail, Todo, WaitingItem } from './types'

const enc = encodeURIComponent

export const session = () => http().get<SessionInfo>('/api/session')

// --- reads ---

/** The open projects, each with its intents under way and its needs-you number; how many machines have a sign-in expired. */
export const projects = () => http().get<{ items: ListedProject[]; signed_out_machines: number }>('/api/projects')

export const project = (id: string) => http().get<{ project: Project; manager: Agent; repositories?: Repository[] }>(`/api/projects/${enc(id)}`)

/** Level two's intents under way, in rank order, each with its needs-you number; how many ended; the other projects' needs-you number. */
export const sidebar = (project: string) => http().get<{ items: Intent[]; ended: number; others_need: number }>(`/api/projects/${enc(project)}/sidebar`)

/** A project's ended intents. */
export const endedIntents = (project: string) => http().get<{ items: Intent[] }>(`/api/projects/${enc(project)}/intents?state=ended`).then(r => r.items)

export const intent = (id: string) => http().get<IntentParts>(`/api/intents/${enc(id)}`)

/** An intent's tasks for its flow. */
export const tasks = (intent: string) => http().get<{ items: Task[] }>(`/api/intents/${enc(intent)}/tasks`).then(r => r.items)

/** A project's live agents (or an intent's). */
export const liveAgents = (project: string, intent?: string) => http().get<{ items: Agent[] }>(withQuery('/api/agents', { project, intent, state: 'live' })).then(r => r.items)

/** A project's closed agents (or an intent's). */
export const closedAgents = (project: string, intent?: string) => http().get<{ items: Agent[] }>(withQuery('/api/agents', { project, intent, state: 'closed' })).then(r => r.items)

/** A thread's head: a task's facts (R7). */
export const task = (id: string) => http().get<{ task: TaskDetail }>(`/api/tasks/${enc(id)}`).then(r => r.task)

/** The names typed in the input box (`i14`, `i14#5`), each as it resolves now in the project. */
export const names = (project: string, typed: string[]) =>
  http().get<{ items: Resolved[] }>(withQuery('/api/names', { project, names: typed.join(',') })).then(r => r.items)

/** One message whole (R14): a long message's rest, read when asked. */
export const message = (id: string) => http().get<{ message: Message; names?: Names }>(`/api/messages/${enc(id)}`)

/** A file's bytes (R16), read with the session's header: never the route opened as a link. */
export const attachment = (id: string) => http().bytes(`/api/attachments/${enc(id)}`)

/** The user's unread messages of one conversation (R15 which, R14 each), a page from `after`. */
export const unread = (c: Conversation, after?: string) =>
  http().get<{ items: Message[]; next?: string }>(withQuery('/api/unread', { place: `${c.channel}:${c.id}`, root: c.root, after }))

export const agent = (id: string) => http().get<{ agent: Agent }>(`/api/agents/${enc(id)}`).then(r => r.agent)

/** What waits for an agent, in the order its sidecar takes it (R24). */
export const waiting = (agent: string) => http().get<{ items: WaitingItem[] }>(`/api/agents/${enc(agent)}/waiting`).then(r => r.items)

/** Which way a page of an output is read: its last rows (none), back from an `older`, or on from a `newer` or an `upto`. */
export type OutputWay = { before?: string; after?: string }

/** One page of an agent's output (R13), by rule 4. */
export const output = (agent: string, way: OutputWay = {}) => http().get<OutputPage>(withQuery(`/api/agents/${enc(agent)}/output`, way))

/** One row of an agent's output with the harness's own frame. */
export const outputRow = (agent: string, seq: number) => http().get<{ item: OutputItem }>(withQuery(`/api/agents/${enc(agent)}/output`, { row: String(seq) })).then(r => r.item)

/** An agent's live processes, read from its machine now (R19). */
export const agentProcesses = (agent: string) => http().get<Processes>(`/api/agents/${enc(agent)}/processes`)

/** A line's diff (R17): its change against its base, or one `commit`'s; on from a page's `after` (`files.next`). */
export const lineDiff = (line: string, way: { commit?: string; after?: string } = {}) => http().get<LineDiff>(withQuery(`/api/lines/${enc(line)}/diff`, way))
export const lineWhole = (line: string, way: { commit?: string; reading: string; path: string }) => http().get<LineWhole>(withQuery(`/api/lines/${enc(line)}/whole`, way))

export const machines = () => http().get<{ items: Machine[]; this: string }>('/api/machines')

/** A machine's agents' processes and leftovers, its output files, its sweeps not final, read from it now (R19, R13, R24). */
export const machineProcesses = (machine: string) => http().get<MachineProcesses>(`/api/machines/${enc(machine)}/processes`)

/** A machine's samples of the last hour (R20). */
export const load = (machine: string) => http().get<Load>(`/api/machines/${enc(machine)}/load`)

/** A project's merge requests, whole, by its intents' rank then the request's id (R9). */
export const merges = (project: string) => http().get<{ items: ProjectMergeRequest[] }>(`/api/projects/${enc(project)}/merges`).then(r => r.items)

/** A project's open to-dos in rank order, and how many are archived (R21). */
export const todos = (project: string) => http().get<{ items: Todo[]; archived: number }>(`/api/projects/${enc(project)}/todos`)

/** A project's archived to-dos, newest first (R21). */
export const archivedTodos = (project: string) => http().get<{ items: Todo[] }>(`/api/projects/${enc(project)}/todos?state=archived`).then(r => r.items)

/** A conversation: a channel's main line, or a thread of it (`root`). */
export interface Conversation {
  channel: 'project' | 'intent'
  id: string
  root?: string
}

/** Which way a page of a conversation is read: back from the newest (none), back from an `older`, around a message, or on from an `upto`. */
export type Way = { before?: string; around?: string; after?: string }

/** One page of a conversation (R14), 50 messages unless `limit` says otherwise. */
export const chat = (c: Conversation, way: Way = {}, limit?: number) =>
  http().get<ChatPage>(withQuery('/api/chat', { place: `${c.channel}:${c.id}`, root: c.root, ...way, limit: limit?.toString() }))

/** The most messages one read of their beginnings names (R14: `GET /api/messages`). */
export const BEGINNINGS_AT_MOST = 200

/** The beginnings of messages (R14), as a page of chat gives them: one read per 200 ids. */
export const beginnings = async (ids: string[]): Promise<Message[]> => {
  const reads: Promise<Message[]>[] = []
  for (let i = 0; i < ids.length; i += BEGINNINGS_AT_MOST)
    reads.push(
      http()
        .get<{ items: Message[] }>(withQuery('/api/messages', { ids: ids.slice(i, i + BEGINNINGS_AT_MOST).join(',') }))
        .then(r => r.items),
    )
  return (await Promise.all(reads)).flat()
}

// --- writes: W1 to W3, W5, W6 (a project), W8 to W17 (an intent) ---

export interface NewProject {
  title: string
  manager: Model
  lead: Model
}

export const addProject = (p: NewProject) => http().post<{ project: Project }>('/api/projects', p)
export const editProject = (id: string, p: Partial<NewProject>) => http().post<{ project: Project }>(`/api/projects/${enc(id)}/edit`, p)
export const archiveProject = (id: string) => http().post<{ project: Project }>(`/api/projects/${enc(id)}/archive`)
export const startManagerAgain = (id: string) => http().post<{ project: Project; start_try: number }>(`/api/projects/${enc(id)}/start-again`)
export const addRepository = (project: string, name: string, source: Source) =>
  http().post<{ repository: Repository }>(`/api/projects/${enc(project)}/repositories`, { name, source })
export const editRepository = (id: string, source: Source) => http().post<{ repository: Repository }>(`/api/repositories/${enc(id)}/edit`, { source })
export const removeRepository = (id: string) => http().post<{ repository: Repository }>(`/api/repositories/${enc(id)}/remove`)

export interface NewIntent {
  title: string
  goal: string
  lead?: Model
}

type IntentReceipt = Receipt<{ intent: Intent }>
export const addIntent = (project: string, i: NewIntent): Promise<IntentReceipt> => http().post(`/api/projects/${enc(project)}/intents`, i)
export const editIntent = (id: string, e: { title?: string; goal?: string; brief?: string }): Promise<IntentReceipt> => http().post(`/api/intents/${enc(id)}/edit`, e)
export const setLead = (id: string, m: Model): Promise<IntentReceipt> => http().post(`/api/intents/${enc(id)}/lead`, m)
export const rankIntent = (id: string, rank: number): Promise<IntentReceipt> => http().post(`/api/intents/${enc(id)}/rank`, { rank })
export const delegate = (id: string, machine: string): Promise<IntentReceipt> => http().post(`/api/intents/${enc(id)}/delegate`, { machine })
export const startTeamAgain = (id: string): Promise<IntentReceipt> => http().post(`/api/intents/${enc(id)}/start-again`)
export const abandon = (id: string, note?: string): Promise<IntentReceipt> => http().post(`/api/intents/${enc(id)}/abandon`, note ? { note } : {})
export const supersede = (id: string, i: NewIntent & { note?: string }): Promise<Receipt<{ intent: Intent; superseded: string }>> =>
  http().post(`/api/intents/${enc(id)}/supersede`, i)
export const split = (id: string, i: NewIntent): Promise<IntentReceipt> => http().post(`/api/intents/${enc(id)}/split`, i)
export const done = (id: string, note?: string): Promise<IntentReceipt> => http().post(`/api/intents/${enc(id)}/done`, note ? { note } : {})

// --- writes: W7 (a machine), W18 and W18a (a to-do) ---

type MachineReceipt = Receipt<{ machine: Machine }>
/** W7: a machine registered under the id the page made. */
export const addMachine = (id: string, name: string): Promise<MachineReceipt> => http().post('/api/machines', { id, name })
export const removeMachine = (id: string): Promise<MachineReceipt> => http().post(`/api/machines/${enc(id)}/remove`)

export interface NewTodo {
  title: string
  text: string
  size: Size | null
}

type TodoReceipt = Receipt<{ todo: Todo }>
export const addTodo = (project: string, t: NewTodo): Promise<TodoReceipt> => http().post(`/api/projects/${enc(project)}/todos`, t)
/** W18 edit: what is given changes; a null size takes the size away. */
export const editTodo = (id: string, e: Partial<NewTodo>): Promise<TodoReceipt> => http().post(`/api/todos/${enc(id)}/edit`, e)
export const rankTodo = (id: string, rank: number): Promise<TodoReceipt> => http().post(`/api/todos/${enc(id)}/rank`, { rank })
export const archiveTodo = (id: string): Promise<TodoReceipt> => http().post(`/api/todos/${enc(id)}/archive`)
export const restoreTodo = (id: string): Promise<TodoReceipt> => http().post(`/api/todos/${enc(id)}/restore`)
/** W18a: the to-do started, the draft it became and its record card. */
export const startTodo = (id: string): Promise<Receipt<{ todo: Todo; intent: Intent; card: string }>> => http().post(`/api/todos/${enc(id)}/start`)

// --- writes: W25 (a message), W28 to W30 (an agent) ---

type AgentReceipt = Receipt<{ agent: Agent }>
/** W28: stop the turn the line showed. */
export const stopTurn = (agent: string, generation: number, turn: number): Promise<AgentReceipt> => http().post(`/api/agents/${enc(agent)}/stop`, { generation, turn })
/** W29: close the start the line showed. */
export const closeAgent = (agent: string, generation: number): Promise<AgentReceipt> => http().post(`/api/agents/${enc(agent)}/close`, { generation })
/** W30: end the processes as the list gave them, each whole. Answered with the sweep as written: no read after its commit can fail. */
export const sweep = (machine: string, processes: Listed[]) => http().post<{ sweep: Sweep }>(`/api/machines/${enc(machine)}/sweep`, { processes }) as Promise<{ sweep: Sweep }>
/** One input with its state (R24): a sweep's receipt. */
export const sweepState = (id: string) => http().get<{ input: { kind: 'sweep'; sweep: Sweep } }>(`/api/inputs/${enc(id)}`).then(r => r.input.sweep)
/** W25: the user's own waiting message taken back; the message as the user reads it now. */
export const takeBack = (message: string): Promise<Receipt<{ message: Message; names?: Names }>> => http().post(`/api/messages/${enc(message)}/take-back`)

/** Ends this session at the daemon and in this browser, then goes to the sign-in path. */
export const signOut = () => http().signOut()


// --- writes: W26 (a gate) ---

/** A gate's verdict: pass, or fail with what happened. */
export type Verdict = { result: 'pass' } | { result: 'fail'; text: string }

/** W26: the gate the card showed, answered: the answer with its receipt (not accepted is a receipt, not a refusal) and the gate as read now. */
export const answerGate = (task: string, v: Verdict): Promise<Receipt<{ answer: GateAnswer; task: TaskDetail & { answers?: GateAnswer[] } }>> =>
  http().post(`/api/tasks/${enc(task)}/answer`, v)

// --- "needs you" and a request: R1's needs, R15's unread list, R11; W27 ---

/** What waits for the user (page.md 7.2): gates, approvals and sign-ins whole, the unread messages' first page. */
export const needs = () => http().get<Needs>('/api/needs')

/** The user's unread messages over every open place (R15 which, R14 each), a page from `after`. */
export const unreadAll = (after?: string) => http().get<{ items: Message[]; next?: string; names?: Names }>(withQuery('/api/unread', { after }))

/** A request whole, as its agent's file holds it; a file request's change (R11, R13). */
export const approvalRequest = (id: string) => http().get<RequestWhole>(`/api/approvals/${enc(id)}/request`)

/** What answers a request: one option it offered, or its form's answer. */
export type Pick = { option: string } | { answer: Record<string, string[]> }

/** W27: the request the card showed, answered: the answer's id, and the request as the user reads it now. */
export const answerApproval = (id: string, p: Pick): Promise<Receipt<{ answer: string; approval: Approval }>> => http().post(`/api/approvals/${enc(id)}/answer`, p)
