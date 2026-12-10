// The middle's "agents" of an intent (page.md 5.3): the list on the left, the picked agent's
// output beside it. The live agents always; the closed ones under them, folded, read when
// unfolded (the manager's decision: the closed list is the slow read).
import { useState } from 'react'
import { ChevronDown, ChevronRight } from 'lucide-react'
import * as calls from '../api/calls'
import type { Agent, IntentParts, Task } from '../api/types'
import { useLive } from '../api/useLive'
import type { Address } from '../app/address'
import { FailedRead, Placeholder } from '../app/frames'
import { go } from '../app/route'
import { AgentLine } from './AgentLine'
import { listed } from './line'
import { Output } from './output/Output'
import { useAgentsText } from './text'

type IntentAddress = Extract<Address, { kind: 'intent' }>

export function AgentsView({ address, parts }: { address: IntentAddress; parts: IntentParts }) {
  const { t } = useAgentsText()
  const live = useLive(`agents:${address.intent}`, ['agents', 'deliveries', 'work'], async () => {
    const [agents, tasks] = await Promise.all([calls.liveAgents(address.project, address.intent), calls.tasks(address.intent)])
    return { agents, tasks }
  })
  const [open, setOpen] = useState(false)
  const closed = useLive(open ? `agents-closed:${address.intent}` : null, ['agents', 'deliveries'], () => calls.closedAgents(address.project, address.intent))
  if (live.error !== undefined && live.data === undefined) return <FailedRead error={live.error} retry={live.retry} />
  if (live.data === undefined) return <Placeholder />
  const all = [...live.data.agents, ...(closed.data ?? [])]
  const nameOf = (id: string) => all.find(a => a.id === id)?.name ?? id.slice(0, 8)
  const picked = all.find(a => a.id === address.agent)
  const pick = (a: Agent) => go({ ...address, view: 'agents', agent: a.id })
  const lines = (agents: Agent[], tasks: Task[]) =>
    listed(agents).map(a => (
      <AgentLine key={a.id} agent={a} team={parts.team?.state} intentNo={parts.intent.no} tasks={tasks} nameOf={nameOf} picked={address.agent === a.id} onPick={() => pick(a)} onWaiting={() => pick(a)} />
    ))
  return (
    <div className="flex min-h-0 flex-1" data-agents="">
      <section aria-label={t('list')} className="flex w-[min(46%,440px)] min-w-[280px] flex-none flex-col overflow-y-auto border-r border-line">
        {live.data.agents.length === 0 ? <p className="px-4 py-6 text-sm text-ink-2">{t('none')}</p> : <ul data-live="">{lines(live.data.agents, live.data.tasks)}</ul>}
        <button type="button" className="flex items-center gap-1 px-4 py-2 text-left text-xs text-ink-2 hover:text-ink" aria-expanded={open} onClick={() => setOpen(o => !o)} data-closed-fold="">
          {open ? <ChevronDown aria-hidden size={12} /> : <ChevronRight aria-hidden size={12} />}
          {closed.data ? t('closedCount', { count: closed.data.length }) : t('closed')}
        </button>
        {open &&
          (closed.error !== undefined && closed.data === undefined ? (
            <FailedRead error={closed.error} retry={closed.retry} />
          ) : closed.data === undefined ? (
            <Placeholder />
          ) : closed.data.length === 0 ? (
            <p className="px-4 pb-4 text-xs text-ink-2">{t('noneClosed')}</p>
          ) : (
            <ul data-closed="">{lines(closed.data, live.data.tasks)}</ul>
          ))}
      </section>
      <section className="min-w-0 flex-1" data-output-pane="">
        {picked ? (
          <Output key={picked.id} agent={picked} tasks={live.data.tasks} intentNo={parts.intent.no} onMessage={m => go({ ...address, right: 'conversation', message: m })} />
        ) : (
          <p className="px-6 py-8 text-sm text-ink-2">{address.agent === undefined ? t('pick') : t('notListed')}</p>
        )}
      </section>
    </div>
  )
}
