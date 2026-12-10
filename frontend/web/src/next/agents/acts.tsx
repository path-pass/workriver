// The user's acts on an agent's line (page.md 5.3, 10): stop the turn the line shows (W28,
// asks nothing; its hint only while something waits for the agent), close the start the line
// shows (W29, asks once, in the words for its role; never disabled while it starts), start a
// teamlead again (W13). Each names the exact target the user saw, runs one at a time, and
// shows its refusal in place.
import { useState } from 'react'
import { Button } from '@/ui/primitives/button'
import { Tip } from '@/ui/Tip'
import { useAct } from '../api/act'
import * as calls from '../api/calls'
import type { Agent } from '../api/types'
import { RefusalLine } from '../app/frames'
import { ActDialog } from '../projects/forms'
import { waitingCount, type Act } from './line'
import { useAgentsText } from './text'

export function LineActs({ agent: a, acts }: { agent: Agent; acts: Act[] }) {
  const { t } = useAgentsText()
  const w = useAct()
  const [closing, setClosing] = useState(false)
  const shown = acts.filter(x => x === 'stop' || x === 'close' || x === 'startAgain')
  if (shown.length === 0) return null
  const stop = (key?: string) => (
    <Button key={key} variant="outline" size="xs" disabled={w.busy} onClick={() => void w.run(() => calls.stopTurn(a.id, a.generation, a.turn!))} data-act="stop">
      {t('acts.stop')}
    </Button>
  )
  return (
    <div className="mt-1.5 flex flex-col gap-1">
      <div className="flex flex-wrap gap-1.5">
        {shown.map(x =>
          x === 'stop' ? (
            // The hint only while something waits for it (the user, 2026-12-02): with nothing waiting, none.
            waitingCount(a) > 0 ? (
              <Tip key={x} text={t('acts.stopHint')}>
                {stop()}
              </Tip>
            ) : (
              stop(x)
            )
          ) : x === 'close' ? (
            <Button key={x} variant="outline" size="xs" onClick={() => setClosing(true)} data-act="close">
              {t('acts.close')}
            </Button>
          ) : (
            <Button key={x} variant="outline" size="xs" disabled={w.busy} onClick={() => void w.run(() => calls.startTeamAgain(a.intent!))} data-act="startAgain">
              {t('acts.startAgain')}
            </Button>
          ),
        )}
      </div>
      {w.error !== null && <RefusalLine error={w.error} />}
      {closing && (
        <ActDialog
          open
          onOpenChange={o => !o && setClosing(false)}
          title={t('acts.closeTitle', { name: a.name })}
          ask={a.role === 'worker' ? t('acts.closeAskWorker', { name: a.name }) : t('acts.closeAsk')}
          submit={t('acts.closeSubmit')}
          danger
          onSubmit={() => calls.closeAgent(a.id, a.generation)}
        />
      )}
    </div>
  )
}
