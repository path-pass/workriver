// The panel's task from the task as the service answers it (`GET /api/tasks/{id}`) and from the
// intent's rows: one place, pure.
import type { Choice } from '@/content/choice/surface'
import { visible } from '@/content/visible'
import type { Agent, Decider, Finding as Found, GateAnswer, GateOption, IntentState, Line, Names, Note as Added, TaskDetail, TaskRow, TeamState } from '../../api/wire'
import { taskName } from '../graph'
import { lineName } from '../LineKey'
import type { Answer, Finding, Late, Note, Task, TaskState, Trace, Unit } from './types'

const STATE: Record<TaskDetail['state'], TaskState> = { todo: 'todo', doing: 'running', waiting: 'waiting', delivered: 'done', answered: 'done', dropped: 'dropped' }

/** What the panel names things by. `rows`: undefined until the intent's tasks are read. */
export interface Around {
  project: string
  intentNo: number
  rows: TaskRow[] | undefined
  lines: Line[]
  agents: ReadonlyMap<string, Agent> | undefined
  names: Names | undefined
  /** Who decides the intent's findings. */
  decider: Decider
  /** How the intent and its team stand. */
  intent: IntentState
  team: TeamState | undefined
}

/** Why the user can no longer add to what a task asks (W39), or drop it (W38): undefined while they can. */
export function lateOf(state: TaskDetail['state'], { intent, team }: Pick<Around, 'intent' | 'team'>): { add?: Late; drop?: Late } {
  const over = state === 'dropped' ? 'dropped' : STATE[state] === 'done' ? 'done' : intent !== 'delegated' ? 'intent' : undefined
  return { add: over, drop: over ?? (team === 'working' ? undefined : 'team') }
}

/** An agent's name, also of one that is closed and in no list; else its id's first characters. */
const agentName = (id: string, { agents, names }: Around): string => {
  const n = names?.[id]
  return agents?.get(id)?.name ?? (n?.kind === 'agent' ? n.name : id.slice(0, 8))
}

/** While it is not delivered, what its agent runs now: the task's own record is written at the delivery. */
function traceOf(t: TaskDetail, agents: Around['agents']): Trace | undefined {
  if (t.agent === null) return undefined
  const now = t.state === 'todo' || t.state === 'doing' ? agents?.get(t.agent) : undefined
  const harness = (now ? now.harness : t.asked?.harness) ?? undefined
  const asked = (now ? now.model : t.asked?.model) ?? undefined
  const model = (now ? now.runs_model : t.ran_model) ?? asked
  return { harness, model, asked: asked === model ? undefined : asked }
}

const ofRow = (t: TaskRow, a: Around): Task => ({
  id: t.id,
  kind: t.kind === 'research' || t.kind === 'design' ? 'implement' : t.kind === 'tests' ? 'review' : t.kind,
  its: { kind: t.kind, subkind: t.subkind, choice: t.choice },
  state: STATE[t.state],
  name: taskName(a.intentNo, t),
  title: t.title,
  agent: t.agent === null ? null : agentName(t.agent, a),
  blind: t.blind || undefined,
  after: t.after,
  input: { text: '', causes: [], notes: [] },
  output: { evidence: [] },
})

const noteOf = (x: Added, a: Around): Note => ({ id: x.id, by: agentName(x.by, a), you: x.by === 'user' || undefined, at: x.at, text: x.text, files: x.files })

const findingOf = (f: Found, a: Around): Finding => ({
  id: f.id, name: f.name, severity: f.level.toUpperCase(), problem: f.text, impact: f.impact, evidence: f.places, recommendation: f.suggestion,
  // An agent wrote the link: one of the web, or none.
  external: f.external && { ...f.external, url: /^https?:\/\//i.test(f.external.url ?? '') ? f.external.url : undefined },
  // No read has a finding that was replaced.
  state: f.state as Finding['state'], note: f.decided_note ?? undefined, decidedBy: f.decided_by === null ? undefined : f.decided_by === 'user' ? 'user' : 'agent', decider: !f.decided_by || f.decided_by === 'user' ? undefined : agentName(f.decided_by, a), decidedAt: f.decided_at ?? undefined, decidedBefore: (f.decided_before ?? undefined) as Finding['decidedBefore'], leadsTo: f.leads_to ?? [], files: f.files, notes: f.notes?.map(x => noteOf(x, a)),
})

/** A gate's options in the form the present page's component reads (content/choice), their words as they may be shown. */
const choiceOf = (options: GateOption[]): Choice => ({
  surface: { version: '1.0', createSurface: { components: [{}, { component: 'ChoicePicker', options: options.map(o => ({ value: o.id, label: visible(o.label) })) }] } },
  needs_note: options.filter(o => o.needs_note).map(o => o.id),
})

const answerOf = (a: GateAnswer): Answer => ({ id: a.id, result: a.result, picked: a.option, note: a.text ?? undefined, at: a.at, files: a.files ?? [], refused: a.reason ?? undefined, said: a.said ?? undefined, told: a.told })

/** The task `t` among the tasks of its intent, the reviews that found its causes with those findings. */
export function unitOf(t: TaskDetail, a: Around): { unit: Unit; n: Task } {
  const caused = t.cause_findings ?? (t.cause_finding ? [t.cause_finding] : [])
  const line = a.lines.find(l => l.id === t.line)
  const n: Task = {
    ...ofRow(t, a),
    branch: line && lineName(line),
    trace: traceOf(t, a.agents),
    times: { you: t.made_by === 'user', by: t.made_by === undefined ? undefined : agentName(t.made_by, a), made: t.made_at, started: t.started_at, delivered: t.delivered_at },
    amended: t.amended_at,
    dropped: t.dropped && { by: agentName(t.dropped.by, a), you: t.dropped.by === 'user', at: t.dropped.at, why: t.dropped.why },
    input: {
      text: t.text,
      causes: [...new Set(caused.map(c => c.task))].map(review => ({ review, findings: caused.filter(c => c.task === review).map(c => c.id) })),
      notes: t.notes.map(x => noteOf(x, a)),
      of: t.reviews ?? undefined,
      readEarlier: t.read_earlier,
      sha: t.reviewed_sha ?? undefined,
      predecessorDropped: t.predecessor_dropped || undefined,
      choice: t.options && choiceOf(t.options),
      asks: t.asks?.map(e => ({ task: e.task, title: e.title, note: e.note, whole: e.note_long || e.note === undefined ? e.delivery : undefined, amended: e.amended_since })),
    },
    standing: t.standing && { gate: t.standing.gate, confirmed: t.standing.confirmed, amended: t.standing.amended_since, replacedBy: t.standing.replaced_by, atWork: t.standing.at_work },
    output: {
      findings: t.findings.map(f => findingOf(f, a)),
      answers: t.answers?.map(answerOf),
      note: t.delivery_note ?? undefined,
      files: t.delivery_files,
      whole: t.delivery_long && t.delivery !== null ? t.delivery : undefined,
      evidence: t.evidence.map(e => ({ command: e.command, result: e.outcome ?? undefined, summary: e.result, files: e.files })),
    },
  }
  const others = (a.rows ?? []).filter(r => r.id !== t.id).map(r => ofRow(r, a))
  for (const { review: id } of n.input.causes) {
    let review = others.find(x => x.id === id)
    // Before the intent's tasks are read, the review is known by its id alone.
    if (!review) others.push((review = { ...n, id, kind: 'review', its: { kind: 'review' }, title: '', input: { text: '', causes: [], notes: [] } }))
    review.output = { evidence: [], findings: caused.filter(c => c.task === id).map(c => findingOf(c, a)) }
  }
  const lead = [...(a.agents?.values() ?? [])].find(x => x.role === 'teamlead' && x.intent === t.intent && x.state !== 'closed')
  // Not read is not known: nothing is said of it then.
  const runs = a.agents === undefined || (lead !== undefined && lead.state !== 'lost' && lead.state !== 'stopped')
  return { unit: { id: t.intent, project: a.project, tasks: [n, ...others], lead: lead?.name, yours: a.decider === 'user' ? 'said' : runs ? undefined : 'noLead', read: a.rows !== undefined, late: lateOf(t.state, a), abandoned: a.intent === 'abandoned' || undefined }, n }
}
