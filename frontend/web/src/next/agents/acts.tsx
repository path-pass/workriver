// The user's acts on an agent's line (page.md 5.3, 10): stop the turn the line shows (W28,
// asks nothing; its hint only while something waits for the agent), close the start the line
// shows (W29, asks once, in the words for its role; never disabled while it starts), start a
// teamlead again (W13) or the manager (W6); "end its processes" and "end these processes" (rows 1 to 3, row 5)
// open its output, where its processes are read and ended (W30). Each names the exact target
// the user saw, runs one at a time, and shows its refusal in place.
import { useState } from 'react'
import { Button } from '@/ui/primitives/button'
import { Tip } from '@/ui/Tip'
import * as calls from '../api/calls'
import type { Agent } from '../api/wire'
import { RefusalLine } from '../app/frames'
import { ActDialog } from '../projects/forms'
import { waitingCount, type Act } from './line'
import { useAgentsText } from './text'

/** `busy`, `error`: the line's write (its stop, its start again), as the line shows it. */
export function LineActs({ agent: a, busy, error, acts, onStop, onStartAgain, onPick }: { agent: Agent; busy: boolean; error: unknown; acts: Act[]; onStop: () => void; onStartAgain: () => void; onPick: () => void }) {
  const { t } = useAgentsText()
  // The start the dialog was opened on: what is submitted, whatever the line shows by then.
  const [closing, setClosing] = useState<Agent | null>(null)
  if (acts.length === 0 && closing === null && error === null) return null
  return (
    <div className="mt-1.5 flex flex-col gap-1">
      <div className="flex flex-wrap gap-1.5">
        {acts.map(x =>
          x === 'stop' ? (
            // The hint only while something waits for it (the user, 2026-12-02): with nothing waiting,
            // none. The button is the same one either way, so a press begun on it ends on it.
            <Tip key={x} text={waitingCount(a) > 0 ? t('acts.stopHint') : null}>
              <Button variant="outline" size="xs" disabled={busy} onClick={onStop} data-act="stop">
                {t('acts.stop')}
              </Button>
            </Tip>
          ) : x === 'close' ? (
            <Button key={x} variant="outline" size="xs" onClick={() => setClosing(a)} data-act="close">
              {t('acts.close')}
            </Button>
          ) : x === 'startAgain' ? (
            <Button key={x} variant="outline" size="xs" disabled={busy} onClick={onStartAgain} data-act="startAgain">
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
      {error !== null && <RefusalLine error={error} />}
      {closing && (
        <ActDialog
          open
          onOpenChange={o => !o && setClosing(null)}
          title={t('acts.closeTitle', { name: closing.name })}
          ask={closing.role === 'worker' ? t('acts.closeAskWorker', { name: closing.name }) : closing.stopped_on ? t('acts.closeAway', { machine: closing.stopped_on }) : t('acts.closeAsk')}
          submit={t('acts.closeSubmit')}
          danger
          onSubmit={() => calls.closeAgent(closing.id, { generation: closing.generation })}
        />
      )}
    </div>
  )
}
