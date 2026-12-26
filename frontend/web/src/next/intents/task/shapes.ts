// The panel's task from the task as the service answers it (`GET /api/tasks/{id}`): one place, pure.
import type { Agent, Names, TaskDetail } from '../../api/wire'
import { taskName } from '../graph'
import type { Task, TaskState } from './types'

const STATE: Record<TaskDetail['state'], TaskState> = { todo: 'todo', doing: 'running', waiting: 'waiting', delivered: 'done', answered: 'done', dropped: 'dropped' }

/** An agent's name, also of one that is closed and in no list; else its id's first characters. */
export const agentName = (id: string, agents: ReadonlyMap<string, Agent> | undefined, names: Names | undefined): string => {
  const n = names?.[id]
  return agents?.get(id)?.name ?? (n?.kind === 'agent' ? n.name : id.slice(0, 8))
}

export function taskOf(t: TaskDetail, intentNo: number, agents: ReadonlyMap<string, Agent> | undefined, names: Names | undefined): Task {
  const c = t.cause_finding
  const asked = t.asked?.model ?? undefined
  const model = t.ran_model ?? asked
  return {
    id: t.id,
    kind: t.kind === 'research' ? 'implement' : t.kind,
    research: t.kind === 'research' || undefined,
    state: STATE[t.state],
    name: taskName(intentNo, t),
    title: t.title,
    agent: t.agent === null ? null : agentName(t.agent, agents, names),
    blind: t.blind || undefined,
    trace: t.agent === null ? undefined : { harness: t.asked?.harness ?? agents?.get(t.agent)?.harness ?? undefined, model, asked: asked === model ? undefined : asked },
    after: t.after,
    input: {
      text: t.text,
      notes: t.notes.map(n => ({ id: n.id, by: agentName(n.by, agents, names), at: n.at, text: n.text })),
      cause: c && { review: c.task, severity: c.level.toUpperCase(), no: c.no, problem: c.text },
      of: t.reviews ?? undefined,
      sha: t.reviewed_sha ?? undefined,
      predecessorDropped: t.predecessor_dropped || undefined,
    },
    output: {
      note: t.delivery_note ?? undefined,
      whole: t.delivery_long && t.delivery !== null ? t.delivery : undefined,
      evidence: t.evidence.map(e => ({ id: e.id, command: e.command, summary: e.result })),
    },
  }
}
