// The user's acts on an agent's line (page.md 5.3, 10): stop the turn the line shows (W28,
// asks nothing; its hint only while something waits for the agent), close the start the line
// shows (W29, asks once, in the words for its role; never disabled while it starts), start a
// teamlead again (W13) or the manager (W6); "end its processes" and "end these processes" (rows 1 to 3, row 5)
// open its output, where its processes are read and ended (W30). Each names the exact target
// the user saw, runs one at a time, and shows its refusal in place.
import { useState, type MouseEvent } from 'react'
import { Button } from '@/ui/primitives/button'
import { Tip } from '@/ui/Tip'
import { useAct } from '../api/act'
import * as calls from '../api/calls'
import type { Agent } from '../api/wire'
import { RefusalLine } from '../app/frames'
import { ActDialog } from '../projects/forms'
import { waitingCount, type Act } from './line'
import { useAgentsText } from './text'

/** `target`: the agent a click is about, as the line showed it when its press began. */
export function LineActs({ agent: a, target, acts, onPick }: { agent: Agent; target: (e: MouseEvent) => Agent; acts: Act[]; onPick: () => void }) {
  const { t } = useAgentsText()
  const w = useAct()
  // The start the dialog was opened on: what is submitted, whatever the line shows by then.
  const [closing, setClosing] = useState<Agent | null>(null)
  const stop = ({ id, generation, turn }: Agent) => void w.run(() => calls.stopTurn(id, { generation, turn }))
  if (acts.length === 0 && closing === null && w.error === null) return null
  return (
    <div className="mt-1.5 flex flex-col gap-1">
      <div className="flex flex-wrap gap-1.5">
        {acts.map(x =>
          x === 'stop' ? (
            // The hint only while something waits for it (the user, 2026-12-02): with nothing waiting,
            // none. The button is the same one either way, so a press begun on it ends on it.
            <Tip key={x} text={waitingCount(a) > 0 ? t('acts.stopHint') : null}>
              <Button variant="outline" size="xs" disabled={w.busy} onClick={e => stop(target(e))} data-act="stop">
                {t('acts.stop')}
              </Button>
            </Tip>
          ) : x === 'close' ? (
            <Button key={x} variant="outline" size="xs" onClick={e => setClosing(target(e))} data-act="close">
              {t('acts.close')}
            </Button>
          ) : x === 'startAgain' ? (
            <Button key={x} variant="outline" size="xs" disabled={w.busy} onClick={() => void w.run<unknown>(() => (a.role === 'manager' ? calls.startManagerAgain(a.project) : calls.startTeamAgain(a.intent!)))} data-act="startAgain">
              {t('acts.startAgain')}
            </Button>
          ) : (
            // Its processes are listed, with their end, in its output (5.3: where the live list is read).
            <Button key={x} variant="outline" size="xs" onClick={onPick} data-act={x}>
              {t(`acts.${x}`)}
            </Button>
          ),
        )}
      </div>
      {w.error !== null && <RefusalLine error={w.error} />}
      {closing && (
        <ActDialog
          open
          onOpenChange={o => !o && setClosing(null)}
          title={t('acts.closeTitle', { name: closing.name })}
          ask={closing.role === 'worker' ? t('acts.closeAskWorker', { name: closing.name }) : t('acts.closeAsk')}
          submit={t('acts.closeSubmit')}
          danger
          onSubmit={() => calls.closeAgent(closing.id, { generation: closing.generation })}
        />
      )}
    </div>
  )
}
