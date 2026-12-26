// The user's acts on an agent's line (page.md 5.3, 10): close the start the line shows (W29,
// asks once, in the words for its role; never disabled while it starts), stop the turn the line
// shows (W28, asks nothing; its hint only while something waits for the agent), start a teamlead
// again (W13) or the manager (W6), and "end processes" (rows 1 to 3, row 5), which opens its
// output, where its processes are read and ended (W30). Four places in one order, each act
// always in its own: a click aimed at one never lands on another. What a press does is
// lib/press.ts's.
import { useState } from 'react'
import * as calls from '../api/calls'
import type { Agent } from '../api/wire'
import { Placed } from '../app/Placed'
import { ActDialog } from '../projects/forms'
import type { Act } from './line'
import { useAgentsText } from './text'

export function LineActs({ agent, acts, waiting, busy, onStop, onStartAgain, onClosing, onProcesses }: {
  agent: Agent
  /** Those its state offers. */
  acts: Act[]
  waiting: number
  /** The line's write (its stop, its start again) is on its way. */
  busy: boolean
  onStop: (on: Agent) => void
  onStartAgain: (on: Agent) => void
  /** A close is sent. */
  onClosing: () => void
  onProcesses: () => void
}) {
  const { t } = useAgentsText()
  // The start the dialog was opened on: what is submitted, whatever the line shows by then.
  const [closing, setClosing] = useState<Agent | null>(null)
  const place = (name: Act) => ({ name, offered: acts.includes(name), target: agent })
  return (
    <div className="mt-1.5 flex flex-wrap gap-x-1.5 gap-y-1" data-acts="">
      <Placed {...place('close')} onAct={setClosing}>{t('acts.close')}</Placed>
      <Placed {...place('stop')} busy={busy} onAct={onStop} tip={waiting > 0 ? t('acts.stopHint') : null}>{t('acts.stop')}</Placed>
      <Placed {...place('startAgain')} busy={busy} onAct={onStartAgain}>{t('acts.startAgain')}</Placed>
      <Placed {...place('endProcesses')} onAct={onProcesses}>{t('acts.endProcesses')}</Placed>
      {closing && (
        <ActDialog
          open
          onOpenChange={o => !o && setClosing(null)}
          title={t('acts.closeTitle', { name: closing.name })}
          ask={closing.role === 'worker' ? t('acts.closeAskWorker', { name: closing.name }) : closing.stopped_on ? t('acts.closeAway', { machine: closing.stopped_on }) : t('acts.closeAsk')}
          submit={t('acts.closeSubmit')}
          danger
          onSubmit={() => {
            onClosing()
            return calls.closeAgent(closing.id, { generation: closing.generation })
          }}
        >
          <p className="font-mono text-xs text-ink-2 tabular-nums" data-start="">{t('start', { n: closing.generation })}</p>
        </ActDialog>
      )}
    </div>
  )
}
