// The picked task's panel under the flow (page.md 5.1a): its own read, live on its record and its
// gate's answers; its place is there at once, its text when read; "not here" for one the reader
// may not read or of another intent.
import { useContext, useMemo } from 'react'
import { visible } from '@/content/visible'
import { Button } from '@/ui/primitives/button'
import * as calls from '../../api/calls'
import { useLive } from '../../api/useLive'
import type { Line, TaskRow } from '../../api/wire'
import { format, type Address } from '../../app/address'
import { FailedRead, isNotHere, NotHere, Placeholder } from '../../app/frames'
import { go } from '../../app/route'
import { ShowConversation } from '../../app/showConversation'
import { SharedNeeds } from '../../attention/shared'
import { useAgents } from '../../chat/agents'
import { AskHead } from '../../chat/cards/Approval'
import { RefsContext, type Lookup } from '../../chat/refs'
import { useEscape } from '../../lib/escape'
import { lineName } from '../LineKey'
import { useIntentText } from '../text'
import { taskOf } from './shapes'
import { Detail } from './TaskDetail'

type IntentAddress = Extract<Address, { kind: 'intent' }>

export function TaskPanel({ address, task, intentNo, lines, rows, narrow }: { address: IntentAddress; task: string; intentNo: number; lines: Line[]; rows: TaskRow[] | undefined; narrow: boolean }) {
  const { t: text, when } = useIntentText()
  const read = useLive(`task-panel:${task}`, ['work', 'inputs'], () => calls.taskWhole(task))
  const agents = useAgents(address.project, address.intent).byId
  // Unpicked, the channel is back on the right; the flow stays, whatever view is kept.
  const close = () => go({ ...address, view: 'flow', task: undefined, message: undefined })
  useEscape('panel', close)
  const names = read.data?.names
  const lookup = useMemo<Lookup>(() => ({ project: address.project, names, agents }), [address.project, names, agents])
  const t = read.data?.task
  if (t === undefined || t.intent !== address.intent)
    return (
      <div className="flex min-h-0 flex-1 items-start overflow-y-auto bg-surface" data-task-panel="">
        <div className="min-w-0 flex-1">{t !== undefined || isNotHere(read.error) ? <NotHere /> : read.error !== undefined ? <FailedRead error={read.error} retry={read.retry} /> : <Placeholder />}</div>
        <Button variant="ghost" size="xs" className="m-2 flex-none" onClick={close} data-close="">{text('task.close')}</Button>
      </div>
    )
  const line = lines.find(l => l.id === t.line)
  const agent = t.agent === null ? undefined : agents?.get(t.agent)
  return (
    <RefsContext.Provider value={lookup}>
      <Detail
        key={t.id}
        n={taskOf(t, intentNo, agents, names)}
        rows={rows}
        branch={line && lineName(line)}
        idle={t.state === 'doing' && agent?.state === 'idle' ? when(agent.state_since_ms) : undefined}
        waits={<Waits task={t.id} open={card => go({ ...address, thread: undefined, right: undefined, message: card })} />}
        link={new URL(format({ kind: 'intent', project: address.project, intent: address.intent, task }), window.location.href).href}
        onPick={review => go({ kind: 'intent', project: address.project, intent: address.intent, task: review })}
        onClose={close}
        narrow={narrow}
      />
    </RefsContext.Provider>
  )
}

/**
 * The request its agent waits on, from "needs you"'s own read and only one of this task: an agent
 * is blocked as a whole, and its request may be of another task.
 */
function Waits({ task, open }: { task: string; open: (card: string) => void }) {
  const { t } = useIntentText()
  const show = useContext(ShowConversation)
  const a = useContext(SharedNeeds)?.data?.approvals.find(x => x.task?.id === task)
  if (!a) return null
  return (
    <span className="text-you-ink">
      <b className="font-mono font-[600]">{visible(a.agent_name)}</b> <AskHead kind={a.approval.kind} /> ·{' '}
      <button
        type="button"
        className="underline underline-offset-2"
        onClick={() => {
          open(a.approval.card)
          show()
        }}
      >
        {t('task.openCard')}
      </button>
    </span>
  )
}
