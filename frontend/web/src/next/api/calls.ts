// The calls of the page (page.md 14.1, 14.2; 21.2's A1 row), each one request (a list, to its
// end: pages.ts). One POST per act of the user, naming the exact target.
import { http, type Receipt } from './client'
import type { Life } from './live'
import { toTheEnd, withQuery, type Page } from './pages'
import type { Agent, ChatPage, Intent, IntentParts, Machine, Message, Model, Project, Repository, SessionInfo, Source, Task } from './types'

const enc = encodeURIComponent

export const session = () => http().get<SessionInfo>('/api/session')

// --- reads ---

export const projects = () => http().get<{ items: Project[] }>('/api/projects').then(r => r.items)

export const project = (id: string) => http().get<{ project: Project; repositories?: Repository[] }>(`/api/projects/${enc(id)}`)

/** Level two's intents under way, in rank order, to the end (while the view that reads lives). */
export const sidebar = (project: string, life: Life) =>
  toTheEnd<Intent>(after => http().get<Page<Intent>>(withQuery(`/api/projects/${enc(project)}/sidebar`, { after })), life)

/** A project's ended intents, one page (50). */
export const endedIntents = (project: string, after?: string) =>
  http().get<Page<Intent>>(withQuery(`/api/projects/${enc(project)}/intents`, { state: 'ended', after }))

export const intent = (id: string) => http().get<IntentParts>(`/api/intents/${enc(id)}`)

/** An intent's tasks for its flow, 500 a page, to the end (while the view that reads lives). */
export const tasks = (intent: string, life: Life) =>
  toTheEnd<Task>(after => http().get<Page<Task>>(withQuery(`/api/intents/${enc(intent)}/tasks`, { after })), life)

/** A project's live agents (or an intent's), to the end (while the view that reads lives). */
export const liveAgents = (project: string, life: Life, intent?: string) =>
  toTheEnd<Agent>(after => http().get<Page<Agent>>(withQuery('/api/agents', { project, intent, state: 'live', after })), life)

export const agent = (id: string) => http().get<{ agent: Agent }>(`/api/agents/${enc(id)}`).then(r => r.agent)

export const machines = () => http().get<{ items: Machine[]; this: string }>('/api/machines')

/** A conversation: a channel's main line, or a thread of it (`root`). */
export interface Conversation {
  channel: 'project' | 'intent'
  id: string
  root?: string
}

let loadedUnder: Promise<string | undefined> | null = null
/**
 * The page machine this page was loaded under, as a chat read names it (`<number>:<machine>`),
 * read once. None when the service names none: the read is then refused by the service.
 */
export function pageMachine(): Promise<string | undefined> {
  loadedUnder ??= session().then(
    s => (s.page_machine ? `${s.page_machine.n}:${s.page_machine.machine}` : undefined),
    e => {
      loadedUnder = null
      throw e
    },
  )
  return loadedUnder
}

/** Which way a page of a conversation is read: back from the newest (none), back from an `older`, around a message, or on from an `upto`. */
export type Way = { before?: string; around?: string; after?: string }

/** One page of a conversation (R14), 50 messages unless `limit` says otherwise. */
export const chat = async (c: Conversation, way: Way = {}, limit?: number) =>
  http().get<ChatPage>(withQuery('/api/chat', { place: `${c.channel}:${c.id}`, root: c.root, hub: await pageMachine(), ...way, limit: limit?.toString() }))

/** The most messages one read of their beginnings names (R14: `GET /api/messages`). */
export const BEGINNINGS_AT_MOST = 200

/** The beginnings of messages (R14), as a page of chat gives them: one read per 200 ids. */
export const beginnings = async (ids: string[]): Promise<Message[]> => {
  const hub = await pageMachine()
  const reads: Promise<Message[]>[] = []
  for (let i = 0; i < ids.length; i += BEGINNINGS_AT_MOST)
    reads.push(
      http()
        .get<{ items: Message[] }>(withQuery('/api/messages', { ids: ids.slice(i, i + BEGINNINGS_AT_MOST).join(','), hub }))
        .then(r => r.items),
    )
  return (await Promise.all(reads)).flat()
}

// --- writes: W1 to W6 (a project), W8 to W17 (an intent) ---

export interface NewProject {
  title: string
  manager: Model
  lead: Model
  approvals: 'ask' | 'auto'
}

export const addProject = (p: NewProject) => http().post<{ project: Project }>('/api/projects', p)
export const editProject = (id: string, p: Partial<NewProject>) => http().post<{ project: Project }>(`/api/projects/${enc(id)}/edit`, p)
export const archiveProject = (id: string) => http().post<{ project: Project }>(`/api/projects/${enc(id)}/archive`)
export const startManagerAgain = (id: string) => http().post<{ project: Project; start_try: number }>(`/api/projects/${enc(id)}/start-again`)
export const setMachineApprovals = (project: string, machine: string, approvals: 'ask' | 'auto' | null) =>
  http().post<{ approvals: string | null; effective: string }>(`/api/projects/${enc(project)}/machines/${enc(machine)}/approvals`, { approvals })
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

/** Ends this session at the daemon and in this browser, then goes to the sign-in path. */
export const signOut = () => http().signOut()
