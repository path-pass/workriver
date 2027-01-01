// The middle's "agents" of an intent (page.md 5.3): the list on the left, the picked agent's
// output beside it. The live agents always; the closed ones under them, folded, taken from the
// one read of the conversation's names (chat/agents.ts) and not read again: the fold only hides.
// Both groups keep their agents and order while the view is open (lib/kept.ts), each agent with
// its state as it is now; "list changed: redraw" takes the others.
import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { ChevronDown, ChevronRight } from 'lucide-react'
import * as calls from '../api/calls'
import type { Agent, IntentOne, Machine } from '../api/wire'
import { useLive } from '../api/useLive'
import type { Address } from '../app/address'
import { isNotHere, Unreachable } from '../api/client'
import { FailedRead, NotHere, Placeholder } from '../app/frames'
import { Announced } from '../app/Announced'
import { Redraw } from '../app/Placed'
import { useOpenMessage } from '../app/openMessage'
import { go } from '../app/route'
import { joined, useAgents } from '../chat/agents'
import { changes, useKept } from '../lib/kept'
import { useActed } from './acted'
import { AgentLine } from './AgentLine'
import { listed } from './line'
import { Output } from './output/Output'
import { useAgentsText } from './text'

type IntentAddress = Extract<Address, { kind: 'intent' }>

export function AgentsView(props: { address: IntentAddress; parts: IntentOne; machines?: Machine[] }) {
  return <Agents key={props.address.intent} {...props} />
}

const byId = (a: Agent) => a.id

/**
 * The intent's agents by the group each belongs in, of the reads, which for a moment may not agree
 * on one that closes or starts (`joined`). One known and in none of them closed or started between
 * two answers: it stays as it was `known` until it is read again.
 */
function united(live: Agent[], named: Iterable<Agent>, intent: string, known: ReadonlyMap<string, Agent>) {
  const by = joined(live, [...named].filter(a => a.intent === intent))
  for (const [id, a] of known) if (!by.has(id)) by.set(id, a)
  const all = [...by.values()]
  return { by, live: all.filter(a => a.state !== 'closed'), closed: all.filter(a => a.state === 'closed') }
}

function Agents({ address, parts, machines }: { address: IntentAddress; parts: IntentOne; machines?: Machine[] }) {
  const { t } = useAgentsText()
  // Each read on the kinds of what it draws (page.md 14.3): the agents and what waits for them; the tasks on work.
  const agents = useLive(`agents:${address.intent}`, ['agents', 'deliveries', 'work', 'projects'], () => calls.liveAgents(address.project, address.intent))
  const tasks = useLive(`agents-tasks:${address.intent}`, ['work'], () => calls.tasks(address.intent))
  const [open, setOpen] = useState(false)
  // The agent whose waiting list is open: "N waiting" on its line opens it, its own fold folds it (one owner).
  const [waitingOf, setWaitingOf] = useState<string | null>(null)
  // The closed ones from the one read of the conversation's names (chat/agents.ts), not read again: the fold only hides them.
  const named = useAgents(address.project, address.intent)
  const known = useRef<ReadonlyMap<string, Agent>>(new Map())
  const now = united(agents.data ?? [], named.byId?.values() ?? [], address.intent, known.current)
  useLayoutEffect(() => {
    known.current = now.by
  })
  const closed = named.byId && now.closed
  const groups = { live: useKept(agents.data && listed(now.live), byId), closed: useKept(closed && listed(closed), byId) }
  // Each list opens with its own read: one that closed between the two stays where it is drawn already.
  const inLive = new Set(groups.live.shown.map(s => s.row.id))
  const shut = groups.closed.shown.filter(s => !inLive.has(s.row.id))
  const acted = useActed()
  const openMessage = useOpenMessage()
  const list = useRef<HTMLElement>(null)
  for (const r of [agents, tasks]) if (r.error !== undefined && r.data === undefined) return <FailedRead error={r.error} retry={r.retry} />
  if (agents.data === undefined || tasks.data === undefined) return <Placeholder />
  const live = { agents: now.live, tasks: tasks.data }
  const all = [...live.agents, ...(closed ?? [])]
  const nameOf = (id: string) => all.find(a => a.id === id)?.name ?? id.slice(0, 8)
  const pick = (a: Agent) => go({ ...address, view: 'agents', agent: a.id })
  const about = (agent: Agent) => ({ agent, machines, intentNo: parts.intent.no, tasks: live.tasks, nameOf, acted: acted(agent.id) })
  // An agent that left its group is as it is now: closed among the live ones, or started again among the closed.
  const lines = (shown: { row: Agent }[]) =>
    shown.map(({ row }) => all.find(a => a.id === row.id) ?? row).map(a => (
      <AgentLine key={a.id} {...about(a)} picked={address.agent === a.id} open={address.agent === a.id} onPick={() => pick(a)}
        onWaiting={() => {
          setWaitingOf(a.id)
          pick(a)
        }}
      />
    ))
  const kept = [groups.live, groups.closed]
  const redraw = () => {
    for (const g of kept) g.again()
    list.current?.focus()
  }
  return (
    <Announced>
      <div className="flex min-h-0 flex-1" data-agents="">
        <section ref={list} tabIndex={-1} aria-label={t('list')} className="flex w-[min(46%,440px)] min-w-[280px] flex-none flex-col overflow-y-auto border-r border-line outline-none">
          <div className="flex h-7 flex-none items-center justify-end border-b border-line px-4">
            <Redraw count={changes(...kept)} onAct={redraw} />
          </div>
          {groups.live.shown.length === 0 ? <p className="px-4 py-6 text-sm text-ink-2">{t('none')}</p> : <ul data-live="">{lines(groups.live.shown)}</ul>}
          <button type="button" className="flex items-center gap-1 px-4 py-2 text-left text-xs text-ink-2 hover:text-ink" aria-expanded={open} onClick={() => setOpen(o => !o)} data-closed-fold="">
            {open ? <ChevronDown aria-hidden size={12} /> : <ChevronRight aria-hidden size={12} />}
            {closed ? t('closedCount', { count: shut.length }) : t('closed')}
          </button>
          {open &&
            (named.error !== undefined && closed === undefined ? (
              <FailedRead error={named.error} retry={named.retry} />
            ) : closed === undefined ? (
              <Placeholder />
            ) : shut.length === 0 ? (
              <p className="px-4 pb-4 text-xs text-ink-2">{t('noneClosed')}</p>
            ) : (
              <ul data-closed="">{lines(shut)}</ul>
            ))}
        </section>
        <section className="min-w-0 flex-1">
          {address.agent === undefined ? (
            <p className="px-6 py-8 text-sm text-ink-2">{t('pick')}</p>
          ) : (
            <Picked key={address.agent} id={address.agent} listed={all} machines={machines} tasks={live.tasks} intentNo={parts.intent.no} nameOf={nameOf} acted={acted(address.agent)} waiting={waitingOf === address.agent} onWaiting={o => setWaitingOf(o ? address.agent! : null)} onMessage={openMessage} />
          )}
        </section>
      </div>
    </Announced>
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
  const one = useLive(here ? null : `agent:${id}`, ['agents', 'deliveries', 'projects'], () => calls.agent(id))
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
