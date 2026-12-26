// The inbox: everything that asks something of the user, across all units, as one list in
// the side panel. One person works one queue; a list keeps order and age where chips would
// only pile up.
import { useContext, useMemo, useState } from 'react'
import { useAct } from '@/work/actions'
import { Button } from '@/ui/primitives/button'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/ui/primitives/collapsible'
import { inbox, type InboxRow } from './select'
import { EVERY } from '@/conversations/select'
import { finderLabel, openFindings, severityCounts } from '@/work/select'
import type { Pick } from '@/work/types'
import { visible } from '@/content/visible'
import { contentLang, useT } from '@/i18n'
import type { Workspace } from '@/workspace/types'
import { AgentContext } from '@/agents/context'
import { Who } from '@/agents/Mark'
import { TerminalButton } from '@/agents/Terminal'
import { taskSession } from '@/agents/select'
import type { Session } from '@/agents/types'
import { Content, Slot, SLOT } from '@/content/Chips'
import { Icon, Mark } from '@/ui/Icon'
import { Tip } from '@/ui/Tip'
import { useSpace } from '@/planning/spaces'
import { openSeat } from '@/planning/Seat'
import { RunSteps } from '@/commands/context'
import { alertLimit, alertValue, topLine } from '@/machines/format'

const GROUPS = ['blocking', 'seats', 'machines', 'decisions', 'messages', 'gaps', 'later'] as const

function Row({ r, sessions, onOpen, onMachines, onTalk }: { r: InboxRow; sessions: Session[]; onOpen: (unit: string, pick: Pick) => void; onMachines: () => void; onTalk: (workspace: string) => void }) {
  const { t, lang, num, waited, when, date } = useT()
  const act = useAct()
  const talkSpace = useSpace(r.talk?.workspace)
  const agents = useContext(AgentContext)
  // A workspace with work active in it and no manager running: the row opens the manager
  // select, preset to who is proposed.
  if (r.seat) {
    const { space, proposal, moved } = r.seat
    const m = space.manager
    return (
      <button type="button" className="irow" data-kind="seat" onClick={() => openSeat(space.id, proposal)}>
        <Icon name="manager" />
        <span className="title"><Slot text={t(m ? 'inbox.seatGone' : 'inbox.seatNone', { workspace: SLOT })}><Content text={space.name} /></Slot> <span className="font-mono text-xs font-normal opacity-80">{space.id}</span></span>
        <span className="meta">
          {m && <span className="flex min-w-0 items-center gap-1"><Who name={m.name} /><span className="truncate">{visible(m.name)}</span></span>}
          {/* The seated session shown by another terminal: said as it is, a new terminal. */}
          <span className="truncate">{moved ? t('inbox.seatMoved') : proposal ? t('inbox.seatProposal') : t('inbox.seatPick')}</span>
          {r.intent && <span className="unit" lang={contentLang(r.intent.title)}>{visible(r.intent.title)}</span>}
        </span>
      </button>
    )
  }
  // A workspace's manager wrote what the user has not read: the row opens that conversation.
  if (r.talk) {
    const m = r.talk
    return (
      <button type="button" className="irow" data-kind="message" onClick={() => onTalk(m.workspace)}>
        <Icon name="talk" />
        <span className="title" lang={contentLang(m.text)}>{m.text}</span>
        <span className="meta">
          <span className="flex-none font-semibold text-you-ink">{t('inbox.unread', { count: m.count })}</span>
          <span className="flex min-w-0 items-center gap-1"><Who name={m.manager} /><span className="truncate">{m.manager}</span></span>
          {/* The conversation with every manager is under no workspace's id. */}
          {m.workspace === EVERY ? <span className="unit">{t('talk.every')}</span> : <span className="unit"><span lang={contentLang(talkSpace?.name)}>{talkSpace?.name}</span> <span className="font-mono">{m.workspace}</span></span>}
        </span>
        <Tip text={when(r.since)}><span className="age">{waited(r.since)}</span></Tip>
      </button>
    )
  }
  // A task's agent answered in its discussion what the user has not read: the row opens the task.
  if (r.discussion) {
    const d = r.discussion
    return (
      <button type="button" className="irow" data-kind="discussion" onClick={() => onOpen(r.unit!.id, r.pick)}>
        <Icon name="talk" />
        <span className="title" lang={contentLang(d.text)}>{d.text}</span>
        <span className="meta">
          <span className="flex-none">{t('inbox.unread', { count: d.count })}</span>
          <span className="flex min-w-0 items-center gap-1"><Who name={d.agent} /><span className="truncate">{d.agent}</span></span>
          <span className="unit" lang={contentLang(r.node?.title)}>{r.node?.title}</span>
        </span>
        <Tip text={when(r.since)}><span className="age">{waited(r.since)}</span></Tip>
      </button>
    )
  }
  // A machine past an alert threshold: the row opens the Machines section.
  // Its level is its colour and its first word; the processes using the most memory follow.
  if (r.alert) {
    const a = r.alert
    const metric = t(`metrics.${a.metric}`)
    const top = topLine(t, lang, a)
    return (
      <button type="button" className="irow" data-kind="machine" data-level={a.level} onClick={onMachines}>
        <Icon name="machine" />
        <span className="title">
          {/* A followed machine's name keeps its own language inside the sentence. */}
          <Slot text={t('inbox.machineAlert', { machine: a.here ? t('metrics.here') : SLOT, metric, value: alertValue(t, lang, a) })}>{!a.here && <Content text={a.machine} />}</Slot>
        </span>
        <span className="meta">
          <span className="level">{t(`metrics.level.${a.level}`)}</span>
          <span className="truncate">{alertLimit(t, a)}</span>
        </span>
        <Tip text={when(r.since)}><span className="age">{waited(r.since)}</span></Tip>
        {top && <span className="meta top" title={top}><span className="truncate">{top}</span></span>}
      </button>
    )
  }
  // An agent waiting in its terminal: the row opens its gate (the question answered here),
  // the button its terminal view.
  if (r.agent) {
    const a = r.agent
    return (
      <div className="irow-pair hold flex items-center gap-1 pr-1">
        <button type="button" className="irow min-w-0" data-kind="agent" onClick={() => agents.answer({ name: a.name, session: a.session, machine: a.machine })}>
          <Icon name="terminal" />
          <span className="title flex min-w-0 items-center gap-1.5"><Who name={a.name} topic={a.topic} /><span className="truncate">{t('inbox.blockedAgent', { agent: visible(a.name) })}</span></span>
          <span className="meta">
            {a.topic && <span className="truncate" lang={contentLang(a.topic)}>{a.topic}</span>}
            <span className="unit opacity-70" lang={contentLang(a.place)}>{a.place}</span>
          </span>
          <Tip text={when(r.since)}><span className="age">{waited(r.since)}</span></Tip>
        </button>
        <TerminalButton agent={a.name} session={a.session} machine={a.machine} className="text-hold-ink" />
      </div>
    )
  }
  // A worker that stopped without delivering: the row opens the task, the button its terminal.
  if (r.kind === 'stalled') {
    const n = r.node!
    const s = n.stalled!
    const agent = n.agent ?? ''
    const ref = `${r.unit!.id}#${n.taskId ?? n.id}`
    // Its instance in its intent's workspace (on its unit's machine, for code): none, or not one alone, no button.
    const live = s.gone ? undefined : taskSession(sessions, n, r.unit!, r.intent?.workspace)
    return (
      <div className="irow-pair flex items-center gap-1 pr-1">
        <button type="button" className="irow min-w-0" data-kind="stalled" onClick={() => onOpen(r.unit!.id, r.pick)}>
          <Icon name="terminal" />
          <span className="title">{s.gone ? t('inbox.stalledGone', { task: ref, agent }) : t('inbox.stalled', { task: ref, agent, ago: waited(r.since) })}</span>
          <span className="meta">
            {s.reminded && <span className="flex-none">{t('inbox.reminded', { time: date(s.reminded) })}</span>}
            <span className="unit"><span className="opacity-70"><span lang={contentLang(r.intent?.title)}>{r.intent?.title}</span>{' / '}</span><span lang={contentLang(r.unit?.title)}>{r.unit?.title}</span></span>
          </span>
          <Tip text={when(r.since)}><span className="age">{waited(r.since)}</span></Tip>
        </button>
        {live && <TerminalButton agent={live.agent} session={live.session} machine={live.machine} />}
      </div>
    )
  }
  // A ready unit that may be merged already (a squash), or ready for long; with no manager
  // to ask, the user checks. The row opens the unit, whose header has the command.
  if (r.kind === 'merge') {
    const u = r.unit!
    return (
      <button type="button" className="irow" data-kind="merge" onClick={() => onOpen(u.id, null)}>
        <Icon name="merge" />
        <span className="title">{u.squash ? t('inbox.mergeSquash', { unit: u.id, into: u.squash.into }) : t('inbox.mergeOverdue', { unit: u.id, ago: waited(r.since) })}</span>
        <span className="meta">
          <span className="flex-none">{t('inbox.mergeCheck')}</span>
          <span className="unit"><span className="opacity-70"><span lang={contentLang(r.intent?.title)}>{r.intent?.title}</span>{' / '}</span><span lang={contentLang(u.title)}>{visible(u.title)}</span></span>
        </span>
        <Tip text={when(r.since)}><span className="age">{waited(r.since)}</span></Tip>
      </button>
    )
  }
  const n = r.node
  const follows = n && r.unit?.tasks.find(x => x.id === n.inputs.find(i => i.primary)?.from)?.taskId
  const open = n && r.kind === 'decision' ? openFindings(n) : []
  const suggested = open.filter(f => f.recommendation).length
  const icon = !n ? 'chev'
    : r.kind === 'gate' || r.kind === 'decision' ? (n.gate ? `gate-${n.gate}` : n.reviewer ?? 'ring')
    : 'no'
  const title = r.chore ? r.chore.title
    : r.kind === 'decision' ? `${finderLabel(t, n!)}${follows ? ` #${follows}` : ''}`
    : n!.title
  const body = (
    <>
      <Icon name={icon} />
      <span className="title" lang={r.kind === 'decision' ? undefined : contentLang(title)}>{title}</span>
      <span className="meta">
        {n?.blind && <Mark name="blind" label={t('task.blindHint')} />}
        {open.length > 0 && <span className="flex-none font-mono">{severityCounts(open)}</span>}
        {suggested > 0 && (
          <Tip text={t('inbox.suggested', { count: suggested })}>
            <span className="inline-flex flex-none items-center gap-0.5">
              <Icon name="agent" className="size-3.5" /><span aria-hidden>{num(suggested)}</span>
              <span className="sr-only">{t('inbox.suggested', { count: suggested })}</span>
            </span>
          </Tip>
        )}
        {r.kind === 'loose' && <span className="flex-none">{t('need.loose')}</span>}
        {r.chore && <Who name={r.chore.by} />}
        {/* Where it is: the intent quietly, then the unit. */}
        <span className="unit"><span className="opacity-70"><span lang={contentLang(r.intent?.title ?? r.project)}>{r.intent?.title ?? r.project}</span>{r.unit && ' / '}</span><span lang={contentLang(r.unit?.title)}>{r.unit?.title}</span></span>
      </span>
      <Tip text={when(r.since)}><span className="age">{waited(r.since)}</span></Tip>
    </>
  )
  if (r.chore) return (
    <Collapsible>
      <CollapsibleTrigger className="irow" data-kind="chore">{body}</CollapsibleTrigger>
      <CollapsibleContent className="pb-2 pl-[34px] text-sm">
        <RunSteps steps={r.chore.steps} ask={{ unit: r.chore.unit, project: r.chore.unit ? undefined : r.chore.project || r.intent?.project, from: r.chore.id, by: r.chore.by }} />
        {/* A chore goes to no one: done, it simply leaves the list. */}
        <Button variant="outline" size="xs" className="mt-2 rounded-sm" onClick={() => act.choreDone(r.chore!.id)}>
          <Icon name="check" className="size-3" />{t('chore.done')}
        </Button>
      </CollapsibleContent>
    </Collapsible>
  )
  return <button type="button" className="irow" data-kind={r.kind} onClick={() => onOpen(r.unit!.id, r.pick)}>{body}</button>
}

// Which groups the user folded (true) or opened (false); a group never touched takes its default.
const FOLDED = 'workriver.inbox.folded'
type Folds = Partial<Record<(typeof GROUPS)[number], boolean>>
const readFolds = (): Folds => { try { return JSON.parse(localStorage.getItem(FOLDED) ?? '{}') ?? {} } catch { return {} } }

/** The inbox as a list in groups, an empty group not drawn; one short line when nothing waits.
 *  Each group folds by its heading; gaps start folded past five rows. */
export function InboxList({ ws, onOpen, onMachines, onTalk }: { ws: Workspace; onOpen: (unit: string, pick: Pick) => void; onMachines: () => void; onTalk: (workspace: string) => void }) {
  const { t, num } = useT()
  const box = useMemo(() => inbox(ws), [ws])
  const [folds, setFolds] = useState(readFolds)
  const fold = (g: (typeof GROUPS)[number], folded: boolean) => {
    const next = { ...folds, [g]: folded }
    setFolds(next)
    try { localStorage.setItem(FOLDED, JSON.stringify(next)) } catch { /* not remembered */ }
  }
  if (!GROUPS.some(g => box[g].length)) return ws.gitPending ? null : <p className="px-2.5 text-sm text-ink-2">{t('inbox.empty')}</p>
  return GROUPS.map(g => box[g].length > 0 && (
    <Collapsible key={g} asChild open={!(folds[g] ?? (g === 'gaps' && box[g].length > 5))} onOpenChange={open => fold(g, !open)}>
      <section className="igroup" aria-labelledby={`inbox-${g}`}>
        <h3 className="mb-1 px-2.5 text-xs font-semibold text-ink-2">
          <CollapsibleTrigger id={`inbox-${g}`} className="group/ihead flex items-baseline gap-1.5 rounded-sm hover:text-ink">
            <Icon name="chev" className="size-3.5 self-center transition-transform group-data-[state=open]/ihead:rotate-90" />
            {t(`inbox.${g}`)}<span className="font-normal">{num(box[g].length)}</span>
          </CollapsibleTrigger>
        </h3>
        <CollapsibleContent asChild>
          <ul className="flex flex-col gap-0.5">{box[g].map(r => <li key={r.key}><Row r={r} sessions={ws.sessions} onOpen={onOpen} onMachines={onMachines} onTalk={onTalk} /></li>)}</ul>
        </CollapsibleContent>
      </section>
    </Collapsible>
  ))
}
