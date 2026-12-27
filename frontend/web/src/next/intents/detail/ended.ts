// What the user has done and can still take back is the page's, by its task, not its form's: once
// a read of the page shows that the task, its intent or its team has ended, a gate's answer or a
// drop still in its seconds is taken back, and so is a decision on a finding that was replaced, whether or not its panel is open. What was written stays
// (page.md 10). One on its way is left alone.
import { useContext, useEffect } from 'react'
import type { IntentState, TaskDetail, TaskState, TeamState } from '../../api/wire'
import { AnswersContext } from './answers'
import { DecisionsContext, type Drawn } from './decisions'

/**
 * The states nothing comes back from, by what an answer (W26) and a drop (W38) act on. No other
 * state takes one back: a list can still say `todo` of a gate its own read already has waiting, and
 * a team that starts or failed can still work. A team finishes (T1) only when no gate waits. An
 * older read never shows an end the newest has not.
 */
const ENDS: Record<'gate' | 'drop', { task: TaskState[]; intent: IntentState[]; team: TeamState[] }> = {
  gate: { task: ['answered', 'dropped'], intent: ['done', 'abandoned'], team: ['finished'] },
  drop: { task: ['delivered', 'answered', 'dropped'], intent: ['done', 'abandoned'], team: ['finished', 'stopped'] },
}

type Seen = Pick<TaskDetail, 'id' | 'state'> & Partial<Pick<TaskDetail, 'findings' | 'amended_at'>>

/**
 * The end of a finding: a read of its review corrected since it was drawn, without it. One that is
 * not corrected since is an older read, which may be from before the finding was added.
 */
const replaced = ({ f, amended }: Drawn, review: Seen | undefined) =>
  review?.findings !== undefined && (review.amended_at ?? '') > (amended ?? '') && !review.findings.some(x => x.id === f.id)

/** `at`: how the intent stands, nothing while it is not read; `tasks`: those of its tasks this read has. */
export function useEnded(id: string, at: { intent: IntentState; team: TeamState | undefined } | undefined, tasks?: readonly Seen[]) {
  const answers = useContext(AnswersContext), decisions = useContext(DecisionsContext)
  useEffect(() => {
    if (!at) return
    const ended = (of: 'gate' | 'drop', task: string) => {
      const ends = ENDS[of], state = tasks?.find(t => t.id === task)?.state
      return ends.intent.includes(at.intent) || (at.team !== undefined && ends.team.includes(at.team)) || (state !== undefined && ends.task.includes(state))
    }
    for (const [task, { intent, delivery }] of Object.entries(answers?.sent ?? {}))
      if (intent === id && delivery.step === 'pending' && ended('gate', task)) answers!.undo(task)
    for (const [task, { intent, step }] of Object.entries(decisions?.made ?? {}))
      if (intent === id && step === 'pending' && ended('drop', task)) decisions!.undo(task)
    for (const [finding, { decision, step }] of Object.entries(decisions?.made ?? {})) {
      const had = decisions!.drawn.get(finding)
      if (decision !== 'drop' && step === 'pending' && had && replaced(had, tasks?.find(t => t.id === had.task))) decisions!.retire(finding)
    }
  })
}
