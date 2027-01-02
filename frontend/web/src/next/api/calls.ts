// The calls of the page (page.md 14.1, 14.2; 21.2's A1 row), each one request (a list whole:
// services.md 4.3). One POST per act of the user, naming the exact target.
import { Broken, http, notRead, together, type Receipt } from './client'
import { withQuery } from './pages'
import { shown, shownOne, shownPage, type ChatPage, type Message, type Needs } from './messages'
import type * as Sent from './wire'
import type {
  Agent, AgentNow, HarnessAnswer, HarnessRequest, Machine, SignIn, AgentOne, AnswerIn, ApprovalAnswered, CloseIn, CommitLinked, CommitNow, DelegateIn, InputOne, Intent, IntentLine, IntentEditIn, IntentIn, IntentNoteIn, IntentNow, IntentOne,
  IntentRankIn, Items, LineCode, LineNow, LineDiff, Listed, Load, MachineIn, MachineNow, MachineProcesses, Machines, ModelIn, OutputOne, OutputPage, OutputRow,
  DropIn, PutOffs, TogetherIn, TogetherOut, Processes, ProjectEditIn, ProjectIn, ProjectList, ProjectMerge, ProjectNow, ProjectOne, ProjectRules, ProjectSchedules, FirstRun, RulesIn, Schedule, ScheduleEditIn, ScheduleIn, RepositoryEditIn, RepositoryIn, RepositoryNow, RequestWhole, Resolution, Session, Sidebar, StopIn,
  Sweep, SweepIn, SweepNow, TaskDropIn, TaskOne, TaskRow, TodoEditIn, TodoIn, TodoNow, TodoRankIn, Todos, UnlinkIn, WaitingItem, WholeFile,
} from './wire'

const enc = encodeURIComponent

/**
 * A field the route always sends to this caller, though the answer's type serves others too
 * (wire.md 3): missing, the answer is the service's fault and is refused, never filled in.
 */
function sent<T>(v: T | null | undefined, field: string): T {
  if (v === undefined || v === null) throw new Broken(field)
  return v
}

/** A machine as the user reads it: with its expired sign-ins (the user's alone). */
export type UserMachine = Omit<Machine, 'sign_in'> & { sign_in: SignIn[] }

export const session = () => http().get<Session>('/api/session')

// --- reads ---

/** The open projects, each with its intents under way and its needs-you number; how many machines have a sign-in expired. */
export const projects = () => http().get<ProjectList>('/api/projects')

export const project = (id: string) => http().get<ProjectOne>(`/api/projects/${enc(id)}`)

/** Level two's intents under way, in rank order, each with its needs-you number; how many ended; the other projects' needs-you number. */
export const sidebar = (project: string) => http().get<Sidebar>(`/api/projects/${enc(project)}/sidebar`)

/** A project's ended intents. */
export const endedIntents = (project: string) => http().get<Items<IntentLine>>(`/api/projects/${enc(project)}/intents?state=ended`).then(r => r.items)

export const intent = (id: string) => http().get<IntentOne>(`/api/intents/${enc(id)}`)

/** An intent's tasks for its flow. */
export const tasks = (intent: string) => http().get<Items<TaskRow>>(`/api/intents/${enc(intent)}/tasks`).then(r => r.items)

/** A project's live agents (or an intent's). */
export const liveAgents = (project: string, intent?: string) => http().get<Items<Agent>>(withQuery('/api/agents', { project, intent, state: 'live' })).then(r => r.items)

/** A project's closed agents (or an intent's). */
export const closedAgents = (project: string, intent?: string) => http().get<Items<Agent>>(withQuery('/api/agents', { project, intent, state: 'closed' })).then(r => r.items)

/** A task whole, with the names of the ids in its texts (R7): its panel. */
export const taskWhole = (id: string) => http().get<TaskOne>(`/api/tasks/${enc(id)}`)

/** A thread's head: a task's facts (R7). */
export const task = (id: string) => taskWhole(id).then(r => r.task)

/** The names typed in the input box (`i14`, `i14#5`), each as it resolves now in the project. */
export const names = (project: string, typed: string[]) =>
  http().get<Items<Resolution>>(withQuery('/api/names', { project, names: typed.join(',') })).then(r => r.items)

/** One message whole (R14): a long message's rest, read when asked. */
export const message = (id: string) => http().get<Sent.MessageOne>(`/api/messages/${enc(id)}`).then(shownOne)

/** An output whole (R27), a gate's answer in its parts. */
export const outputWhole = (id: string) => http().get<OutputOne>(`/api/outputs/${enc(id)}`)

/** A file's bytes (R16), read with the session's header: never the route opened as a link. */
export const attachment = (id: string) => http().bytes(`/api/attachments/${enc(id)}`)

/** The user's unread messages of one conversation (R15 which, R14 each), a page from `after`. */
export const unread = (c: Conversation, after?: string) =>
  http().get<Sent.MessagePage>(withQuery('/api/unread', { place: `${c.channel}:${c.id}`, root: c.root, after })).then(shownPage)

export const agent = (id: string) => http().get<AgentOne>(`/api/agents/${enc(id)}`).then(r => r.agent)

/** What waits for an agent, in the order its sidecar takes it (R24). */
export const waiting = (agent: string) => http().get<Items<WaitingItem>>(`/api/agents/${enc(agent)}/waiting`).then(r => r.items)

/** Which way a page of an output is read: its last rows (none), back from an `older`, or on from a `newer` or an `upto`. */
export type OutputWay = { before?: string; after?: string }

/** One page of an agent's output (R13), by rule 4. */
export const output = (agent: string, way: OutputWay = {}) => http().get<OutputPage>(withQuery(`/api/agents/${enc(agent)}/output`, way))

/** One row of an agent's output with the harness's own frame. */
export const outputRow = (agent: string, seq: number, file: string, generation: number) => http().get<OutputRow>(withQuery(`/api/agents/${enc(agent)}/output`, { row: String(seq), file, generation: String(generation) })).then(r => r.item)

/** An agent's live processes, read from its machine now (R19). */
export const agentProcesses = (agent: string) => http().get<Processes>(`/api/agents/${enc(agent)}/processes`)

/** A line's diff (R17): its change against its base, or one `commit`'s; on from a page's `after` (`files.next`). */
export const lineDiff = (line: string, way: { commit?: string; after?: string } = {}) => http().get<LineDiff>(withQuery(`/api/lines/${enc(line)}/diff`, way))
export const lineWhole = (line: string, way: { commit?: string; reading: string; path: string }) => http().get<WholeFile>(withQuery(`/api/lines/${enc(line)}/whole`, way))

/** What there is of a line's code (R17): its copy, why a newer one did not come, its machine. No git is run on that machine. */
export const lineCode = (line: string) => http().get<LineCode>(`/api/lines/${enc(line)}/code`)
/** A line's commits with what each changed, and no patch (R17). */
export const lineCommits = (line: string) => http().get<LineDiff>(`/api/lines/${enc(line)}/diff?patches=no`)
/** Links a commit of the task's line to it by hand; the later link stands (W40). */
export const linkCommit = (task: string, commit: string): Promise<Receipt<CommitLinked>> => http().post(`/api/tasks/${enc(task)}/commits`, { commit } satisfies CommitNow)
export const unlinkCommit = (commit: string, task: string): Promise<Receipt<CommitNow>> => http().post('/api/commits/unlink', { commit, task } satisfies UnlinkIn)

/** The user's R3 includes the data socket and each machine's expired sign-ins. */
export const machines = (): Promise<Omit<Machines, 'items'> & { items: UserMachine[]; socket: string }> =>
  http()
    .get<Machines>('/api/machines')
    .then(r => ({ ...r, socket: sent(r.socket, 'socket'), items: r.items.map(m => ({ ...m, sign_in: sent(m.sign_in, 'sign_in') })) }))

/** A machine's agents' processes and leftovers, its output files, its sweeps not final, read from it now (R19, R13, R24). */
export const machineProcesses = (machine: string) => http().get<MachineProcesses>(`/api/machines/${enc(machine)}/processes`)

/** A machine's samples of the last hour (R20). */
export const load = (machine: string) => http().get<Load>(`/api/machines/${enc(machine)}/load`)

/** A project's merge requests, whole, by its intents' rank then the request's id (R9). */
export const merges = (project: string) => http().get<Items<ProjectMerge>>(`/api/projects/${enc(project)}/merges`).then(r => r.items)

/** A project's open to-dos in rank order, and how many are archived (R21). */
export const todos = (project: string): Promise<Omit<Todos, 'archived'> & { archived: number }> =>
  http()
    .get<Todos>(`/api/projects/${enc(project)}/todos`)
    .then(r => ({ ...r, archived: sent(r.archived, 'archived') }))

/** The findings put off in a project's intents (R21). */
/** Each finding put off with its intent, which the answer has once. */
export type PutOff = PutOffs['items'][number] & { of: PutOffs['intents'][number] }
export const putOff = async (project: string): Promise<{ items: PutOff[] }> => {
  const { items, intents } = await http().get<PutOffs>(`/api/projects/${enc(project)}/put-off`)
  const by = new Map(intents.map(i => [i.id, i]))
  return { items: items.map(i => ({ ...i, of: by.get(i.intent)! })) }
}

/** A project's archived to-dos, newest first (R21). */
export const archivedTodos = (project: string) => http().get<Todos>(`/api/projects/${enc(project)}/todos?state=archived`).then(r => r.items)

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
  http()
    .get<Sent.ChatPage>(withQuery('/api/chat', { place: `${c.channel}:${c.id}`, root: c.root, ...way, limit: limit?.toString() }))
    .then(({ messages, records, ...rest }): ChatPage => ({ ...rest, messages: shown(messages, records) }))

/** The most messages one read of their beginnings names (R14: `GET /api/messages`). */
export const BEGINNINGS_AT_MOST = 200

/** The beginnings of messages (R14), as a page of chat gives them: one read per 200 ids. */
export const beginnings = async (ids: string[]): Promise<Message[]> => {
  const reads: Promise<Message[]>[] = []
  for (let i = 0; i < ids.length; i += BEGINNINGS_AT_MOST)
    reads.push(
      http()
        .get<Sent.MessageItems>(withQuery('/api/messages', { ids: ids.slice(i, i + BEGINNINGS_AT_MOST).join(',') }))
        .then(r => shown(r.items, r.records)),
    )
  return (await together(reads)).flat()
}

// --- writes: W1 to W3, W5, W6 (a project), W8 to W17 (an intent) ---

/** R2b: a project's three texts of rules; W2b and W2d, each answered with the three after it. */
export const rules = (project: string) => http().get<ProjectRules>(`/api/projects/${enc(project)}/rules`)
export const saveRules = (project: string, r: RulesIn): Promise<Receipt<ProjectRules>> => http().post(`/api/projects/${enc(project)}/rules`, r)
export const answerRules = (suggestion: string, accept: boolean): Promise<Receipt<ProjectRules>> => http().post(`/api/rules/${enc(suggestion)}/${accept ? 'accept' : 'decline'}`)

/** R28: a project's schedules with the suggestions that wait, one suggestion whatever became of it, and when a daily rule would first run, were it put in force now; W42 and W44, each answered with the schedules after it. */
export const schedules = (project: string) => http().get<ProjectSchedules>(`/api/projects/${enc(project)}/schedules`)
export const schedule = (project: string, id: string) => http().get<Schedule>(`/api/projects/${enc(project)}/schedules/${enc(id)}`)
export const firstRun = (project: string, at: string, zone: string) => http().get<FirstRun>(withQuery(`/api/projects/${enc(project)}/schedules/first`, { at, zone }))
export const makeSchedule = (project: string, s: ScheduleIn): Promise<Receipt<ProjectSchedules>> => http().post(`/api/projects/${enc(project)}/schedules`, s)
export const editSchedule = (id: string, s: ScheduleEditIn): Promise<Receipt<ProjectSchedules>> => http().post(`/api/schedules/${enc(id)}/edit`, s)
export const setSchedule = (id: string, act: 'pause' | 'resume' | 'delete' | 'accept' | 'decline'): Promise<Receipt<ProjectSchedules>> => http().post(`/api/schedules/${enc(id)}/${act}`)
/** `last`: the message of the last run the page shows, so that two presses on one start one. */
export const runSchedule = (id: string, last: string | null): Promise<Receipt<ProjectSchedules>> => http().post(`/api/schedules/${enc(id)}/run`, { last })

export type ProjectReceipt = Receipt<ProjectNow>
type RepositoryReceipt = Receipt<RepositoryNow>
export const addProject = (p: ProjectIn): Promise<ProjectReceipt> => http().post('/api/projects', p)
export const editProject = (id: string, p: ProjectEditIn): Promise<ProjectReceipt> => http().post(`/api/projects/${enc(id)}/edit`, p)
export const archiveProject = (id: string): Promise<ProjectReceipt> => http().post(`/api/projects/${enc(id)}/archive`)
export const moveManager = (id: string, machine: string): Promise<ProjectReceipt> => http().post(`/api/projects/${enc(id)}/manager-machine`, { machine })
export const startManagerAgain = (id: string): Promise<ProjectReceipt> => http().post(`/api/projects/${enc(id)}/start-again`)
export const addRepository = (project: string, r: RepositoryIn): Promise<RepositoryReceipt> => http().post(`/api/projects/${enc(project)}/repositories`, r)
export const editRepository = (id: string, r: RepositoryEditIn): Promise<RepositoryReceipt> => http().post(`/api/repositories/${enc(id)}/edit`, r)
export const removeRepository = (id: string): Promise<RepositoryReceipt> => http().post(`/api/repositories/${enc(id)}/remove`)

type IntentReceipt = Receipt<IntentNow>
export const addIntent = (project: string, i: IntentIn): Promise<IntentReceipt> => http().post(`/api/projects/${enc(project)}/intents`, i)
export const editIntent = (id: string, e: IntentEditIn): Promise<IntentReceipt> => http().post(`/api/intents/${enc(id)}/edit`, e)
export const setLead = (id: string, m: ModelIn): Promise<IntentReceipt> => http().post(`/api/intents/${enc(id)}/lead`, m)
export const rankIntent = (id: string, r: IntentRankIn): Promise<IntentReceipt> => http().post(`/api/intents/${enc(id)}/rank`, r)
export const delegate = (id: string, d: DelegateIn): Promise<IntentReceipt> => http().post(`/api/intents/${enc(id)}/delegate`, d)
export const startTeamAgain = (id: string, body?: Sent.StartAgainIn): Promise<IntentReceipt> => http().post(`/api/intents/${enc(id)}/start-again`, body)
/** W41: ends a line, with why; its branch is not merged. */
export const dropLine = (line: string, reason: string): Promise<Receipt<LineNow>> => http().post(`/api/lines/${enc(line)}/drop`, { reason } satisfies TaskDropIn)
export const abandon = (id: string, n: IntentNoteIn): Promise<IntentReceipt> => http().post(`/api/intents/${enc(id)}/abandon`, n)
export const supersede = (id: string, i: IntentIn): Promise<IntentReceipt> => http().post(`/api/intents/${enc(id)}/supersede`, i)
export const split = (id: string, i: IntentIn): Promise<IntentReceipt> => http().post(`/api/intents/${enc(id)}/split`, i)
export const done = (id: string, n: IntentNoteIn): Promise<IntentReceipt> => http().post(`/api/intents/${enc(id)}/done`, n)

// --- writes: W7 (a machine), W18 and W18a (a to-do) ---

/** W33. Only the service can confirm an inspection number. */
export const harnesses = (machine: string, body: HarnessRequest) =>
  http().post<HarnessAnswer>(`/api/machines/${enc(machine)}/harnesses`, body) as Promise<HarnessAnswer>

type MachineReceipt = Receipt<MachineNow>
export const removeHarness = (machine: string, harness: string): Promise<MachineReceipt> =>
  http().post(`/api/machines/${enc(machine)}/harnesses/${enc(harness)}/remove`)

/** W7: a machine registered under the id the page made. */
export const addMachine = (m: MachineIn): Promise<MachineReceipt> => http().post('/api/machines', m)
export const removeMachine = (id: string): Promise<MachineReceipt> => http().post(`/api/machines/${enc(id)}/remove`)

/** W37: findings put off, done together or dropped. */
export const doTogether = (findings: string[]) => http().post<TogetherOut>('/api/findings/together', { findings } satisfies TogetherIn)
export const dropFindings = (findings: string[], reason: string) => http().post<{ items: string[] }>('/api/findings/drop', { findings, reason } satisfies DropIn)

type TodoReceipt = Receipt<TodoNow>
export const addTodo = (project: string, t: TodoIn): Promise<TodoReceipt> => http().post(`/api/projects/${enc(project)}/todos`, t)
/** W18 edit: what is given changes; a null size takes the size away. */
export const editTodo = (id: string, e: TodoEditIn): Promise<TodoReceipt> => http().post(`/api/todos/${enc(id)}/edit`, e)
export const rankTodo = (id: string, r: TodoRankIn): Promise<TodoReceipt> => http().post(`/api/todos/${enc(id)}/rank`, r)
export const archiveTodo = (id: string): Promise<TodoReceipt> => http().post(`/api/todos/${enc(id)}/archive`)
export const restoreTodo = (id: string): Promise<TodoReceipt> => http().post(`/api/todos/${enc(id)}/restore`)
/** W18a: the to-do started, the draft it became and its record card. */
export const startTodo = (id: string): Promise<Receipt<Omit<TodoNow, 'intent'> & { intent: Intent }>> =>
  http()
    .post<TodoNow>(`/api/todos/${enc(id)}/start`)
    .then(r => (notRead(r) ? r : { ...r, intent: sent(r.intent, 'intent') }))

// --- writes: W25 (a message), W28 to W30 (an agent) ---

type AgentReceipt = Receipt<AgentNow>
/** W28: stop the turn the line showed. */
export const stopTurn = (agent: string, s: StopIn): Promise<AgentReceipt> => http().post(`/api/agents/${enc(agent)}/stop`, s)
/** W29: close the start the line showed. */
export const closeAgent = (agent: string, c: CloseIn): Promise<AgentReceipt> => http().post(`/api/agents/${enc(agent)}/close`, c)
/** W30: end the processes as the list gave them, each whole. Answered with the sweep as written: no read after its commit can fail. */
export const sweep = (machine: string, processes: Listed[]) => http().post<SweepNow>(`/api/machines/${enc(machine)}/sweep`, { processes } satisfies SweepIn) as Promise<SweepNow>
/** One input with its state (R24): a sweep's receipt. */
export const sweepState = (id: string): Promise<Sweep> =>
  http()
    .get<InputOne>(`/api/inputs/${enc(id)}`)
    .then(r => {
      if (r.input.kind !== 'sweep') throw new Error(`input ${id} is a ${r.input.kind}, not a sweep`)
      return r.input.sweep
    })
/** W25: the user's own waiting message taken back; the message as the user reads it now. */
export const takeBack = (message: string) => http().post<Receipt<Sent.MessageOne>>(`/api/messages/${enc(message)}/take-back`).then(r => shownOne(r))

/** Ends this session at the daemon and in this browser, then goes to the sign-in path. */
export const signOut = () => http().signOut()

// --- "needs you" and a request: R1's needs, R15's unread list, R11; W27 ---

/** What waits for the user (page.md 7.2): gates, approvals and sign-ins whole, the unread messages' first page. */
export const needs = () => http().get<Sent.Needs>('/api/needs').then(({ messages, ...rest }): Needs => ({ ...rest, messages: shownPage(messages) }))

/** The user's unread messages over every open place (R15 which, R14 each), a page from `after`. */
export const unreadAll = (after?: string) => http().get<Sent.MessagePage>(withQuery('/api/unread', { after })).then(shownPage)

/** A request whole, as its agent's file holds it; a file request's change (R11, R13). */
export const approvalRequest = (id: string) => http().get<RequestWhole>(`/api/approvals/${enc(id)}/request`)

/** W27: the request the card showed, answered (one option it offered, or its form's answer): the answer's id, and the request as the user reads it now. */
export const answerApproval = (id: string, p: AnswerIn): Promise<Receipt<ApprovalAnswered>> => http().post(`/api/approvals/${enc(id)}/answer`, p)
