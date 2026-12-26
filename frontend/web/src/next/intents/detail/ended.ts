// What the user has done and can still take back is the page's, by its task, not its form's: once
// a read of the page shows that the task, its intent or its team has ended, a gate's answer or a
// drop still in its seconds is taken back, whether or not its panel is open. What was written stays
// (page.md 10). One on its way is left alone.
import { useContext, useEffect } from 'react'
import type { IntentState, TaskDetail, TeamState } from '../../api/wire'
import { AnswersContext } from './answers'
import { DecisionsContext } from './decisions'
import { lateOf } from './shapes'

/** `at`: how the intent stands, nothing while it is not read; `tasks`: those of its tasks this read has. */
export function useEnded(id: string, at: { intent: IntentState; team: TeamState | undefined } | undefined, tasks?: readonly Pick<TaskDetail, 'id' | 'state'>[]) {
  const answers = useContext(AnswersContext), decisions = useContext(DecisionsContext)
  useEffect(() => {
    if (!at) return
    const stateOf = (task: string) => tasks?.find(t => t.id === task)?.state
    for (const [task, { intent, delivery }] of Object.entries(answers?.sent ?? {}))
      if (intent === id && delivery.step === 'pending' && (at.intent === 'abandoned' || (stateOf(task) ?? 'waiting') !== 'waiting')) answers!.undo(task)
    for (const [task, { intent, step }] of Object.entries(decisions?.made ?? {}))
      if (intent === id && step === 'pending' && lateOf(stateOf(task) ?? 'doing', at).drop) decisions!.undo(task)
  })
}
