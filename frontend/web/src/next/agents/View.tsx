// The middle's "agents" of an intent (page.md 5.3): the list on the left, the picked agent's
// output beside it. The live agents always; the closed ones under them, folded, read when
// unfolded (the manager's decision: the closed list is the slow read).
import { useEffect, useRef, useState } from 'react'
import { ChevronDown, ChevronRight } from 'lucide-react'
import * as calls from '../api/calls'
import type { Agent, IntentParts, Task } from '../api/types'
import { useLive } from '../api/useLive'
import type { Address } from '../app/address'
import { Unreachable } from '../api/client'
import { FailedRead, isNotHere, NotHere, Placeholder } from '../app/frames'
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
  // The agent whose waiting list is open: "N waiting" on its line opens it, its own fold folds it (one owner).
  const [waitingOf, setWaitingOf] = useState<string | null>(null)
  const closed = useLive(open ? `agents-closed:${address.intent}` : null, ['agents', 'deliveries'], () => calls.closedAgents(address.project, address.intent))
  if (live.error !== undefined && live.data === undefined) return <FailedRead error={live.error} retry={live.retry} />
  if (live.data === undefined) return <Placeholder />
  const all = [...live.data.agents, ...(closed.data ?? [])]
  const nameOf = (id: string) => all.find(a => a.id === id)?.name ?? id.slice(0, 8)
  const pick = (a: Agent) => go({ ...address, view: 'agents', agent: a.id })
  const toMessage = (m: string) => go({ ...address, right: 'conversation', message: m })
  const lines = (agents: Agent[], tasks: Task[]) =>
    listed(agents).map(a => (
      <AgentLine key={a.id} agent={a} team={parts.team?.state} intentNo={parts.intent.no} tasks={tasks} nameOf={nameOf} picked={address.agent === a.id} onPick={() => pick(a)} onMessage={toMessage}
        onWaiting={() => {
          setWaitingOf(a.id)
          pick(a)
        }}
      />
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
      <section className="min-w-0 flex-1">
        {address.agent === undefined ? (
          <p className="px-6 py-8 text-sm text-ink-2">{t('pick')}</p>
        ) : (
          <Picked key={address.agent} id={address.agent} listed={all} tasks={live.data.tasks} intentNo={parts.intent.no} nameOf={nameOf} waiting={waitingOf === address.agent} onWaiting={o => setWaitingOf(o ? address.agent! : null)} onMessage={toMessage} />
        )}
      </section>
    </div>
  )
}

/**
 * The agent the address names, as the lists hold it; one they do not hold (closed while its
 * output was open, or the closed list folded) is read alone. Its output stays open meanwhile,
 * with the agent as last known, while that read is on its way or the service cannot be
 * reached; a refusal of it is shown.
 */
export function Picked({ id, listed, ...rest }: { id: string; listed: Agent[] } & Omit<Parameters<typeof Output>[0], 'agent'>) {
  const here = listed.find(a => a.id === id)
  const one = useLive(here ? null : `agent:${id}`, ['agents', 'deliveries'], () => calls.agent(id))
  const last = useRef<Agent | undefined>(undefined)
  const refused = !here && one.error !== undefined && !(one.error instanceof Unreachable)
  const agent = refused ? undefined : (here ?? one.data ?? last.current)
  useEffect(() => {
    if (agent) last.current = agent
  })
  if (refused && isNotHere(one.error)) return <NotHere />
  if (agent === undefined) return one.error !== undefined ? <FailedRead error={one.error} retry={one.retry} /> : <Placeholder />
  return <Output agent={agent} {...rest} />
}
