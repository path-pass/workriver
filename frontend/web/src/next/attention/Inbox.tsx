// The rows of "needs you" in their groups: of the present page's attention/Inbox.tsx. Each is a
// link to where its thing is dealt with, and holds no answer; a message has "mark read" beside it
// (W24). Which rows stand in the list, and until when, is Needs.tsx's.
import { useContext, useMemo, useState, type ReactNode } from 'react'
import { Button } from '@/ui/primitives/button'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/ui/primitives/collapsible'
import { contentLang } from '@/i18n'
import { cn } from '@/lib/utils'
import { visible, visibleStrict } from '@/content/visible'
import { Icon, Mark } from '@/ui/Icon'
import { Tip } from '@/ui/Tip'
import * as calls from '../api/calls'
import { useAct } from '../api/act'
import { markRead } from '../api/conversation'
import { useLive } from '../api/useLive'
import type { Message } from '../api/messages'
import { RefusalLine } from '../app/frames'
import { OrderContext } from '../app/order'
import { PICKED, TONE } from '../app/roles'
import { ShowWork } from '../app/showConversation'
import { AskHead } from '../chat/cards/Approval'
import { useCalled, useChatText, useFoundMerged } from '../chat/text'
import { useAgentsText, useCause, useNotice } from '../agents/text'
import { kindIcon, kindName } from '../intents/kinds'
import { useIntentText } from '../intents/text'
import { useMinute } from '../lib/clock'
import { useProjectsText } from '../projects/text'
import { words } from '../projects/words'
import { useAttentionText } from './text'
import { GROUPS, LOG, type Group, type InboxRow } from './select'
import { goToNeed, inConversation, useNeeds, type AllNeeds } from './shared'

/** A row as the list holds it. */
export interface Listed {
  row: InboxRow
  /** It no longer waits: it keeps its place, and says so. */
  settled: boolean
  /** By the reader's act in this list. */
  here: boolean
}

interface Naming {
  titles: AllNeeds['project_titles']
  names: AllNeeds['names']
  /** The machines' names by id; none before they are read. */
  machines: ReadonlyMap<string, string>
}

/** What a row does besides leading there: `read`, the user marked it so. */
interface Acts { read: (r: InboxRow) => void }

/** An id's page name, as the answer names it; the id itself when it is not here. */
function nameOf(names: AllNeeds['names'], id: string): string {
  const n = names[id]
  return n !== undefined && n.kind !== 'not_here' ? visible(n.name) : id
}

/** What a row draws. `kind`: its look (index.css `.irow`). */
interface Drawn {
  kind: string
  level?: string
  icon: string
  title: ReactNode
  /** The title's language, where it is someone's text. */
  lang?: string
  meta?: ReactNode
  /** A line under both; someone's words (`asks`) in two, with how many more they ask. */
  under?: string
  asks?: { more: number }
  open(): void
}

/** Where it is: the project quietly (a page name is one project's alone), then the thing. */
function Place({ project, thing }: { project: string; thing?: string }) {
  return <span className="unit"><span className="opacity-70"><span lang={contentLang(project)}>{visible(project)}</span>{thing && ' / '}</span>{thing && <span lang={contentLang(thing)}>{visible(thing)}</span>}</span>
}

function useDrawn(r: InboxRow, { titles, names, machines }: Naming): Drawn {
  const { t, num, waited, lang } = useAttentionText()
  const chat = useChatText()
  const intents = useIntentText()
  const projects = useProjectsText()
  const agents = useAgentsText()
  const cause = useCause()
  const notice = useNotice()
  const called = useCalled()
  const foundMerged = useFoundMerged()
  const work = useContext(ShowWork)
  const project = (id: string) => titles[id] ?? id
  const open = () => {
    goToNeed(r, 'needs')
    if (!inConversation(r)) work()
  }
  switch (r.kind) {
    case 'approval': {
      const a = r.approval
      return {
        kind: 'agent', icon: 'terminal',
        title: <><b className="font-mono font-[600]">{visible(a.agent_name)}</b> <AskHead kind={a.approval.kind} /></>,
        meta: <>{a.task !== null && <span className="flex-none font-mono">{a.task.name}</span>}<Place project={project(a.project)} /></>,
        // What a question asks is on its card, whole.
        under: a.approval.kind === 'question' ? undefined : visibleStrict(a.approval.summary),
        open,
      }
    }
    case 'stopped': {
      const s = r.stopped
      const agent = visible(s.agent_name)
      return {
        kind: 'stalled', icon: 'terminal',
        title: s.gone ? t('stoppedGone', { task: s.name, agent }) : t('stopped', { task: s.name, agent, ago: waited(r.since) }),
        meta: <Place project={project(s.project)} thing={s.title} />,
        open,
      }
    }
    case 'gate': {
      const g = r.gate
      return {
        kind: 'gate', icon: kindIcon({ kind: 'gate', subkind: g.subkind }, 'you'),
        title: <><span className="font-mono">{g.name}</span> <span className="font-normal opacity-70">{kindName(intents.t, { kind: 'gate', subkind: g.subkind, choice: g.choice })}</span> {visible(g.title)}</>, lang: contentLang(g.title),
        meta: <>{g.commit && <span className="flex-none font-mono" data-commit="">{g.commit.slice(0, 8)}</span>}<Place project={project(g.project)} thing={g.line.title} /></>,
        open,
      }
    }
    case 'question': {
      const q = r.question
      return {
        kind: 'gate', icon: 'talk',
        title: t('asks', { agent: called(q.agent_name, q.role) }),
        meta: <Place project={project(q.project)} thing={q.intent?.title} />,
        under: visible(q.title), asks: q,
        open,
      }
    }
    case 'rules':
      return {
        kind: 'gate', icon: 'pen',
        title: t(`rules.${r.rules.audience}`),
        meta: <Place project={project(r.rules.project)} />,
        open,
      }
    case 'lead': {
      const l = r.lead
      const said = words(l.shown, lang, cause)
      const word = visible(projects.t(`intent.${said.key}`, said.values))
      return {
        kind: 'seat', icon: 'manager',
        title: l.tries === null ? t('leadGone', { intent: `i${l.no}` }) : t('leadKeepsStopping', { intent: `i${l.no}`, tries: num(l.tries) }),
        meta: <><span className={`truncate ${TONE[said.tone]}`} title={word}>{word}</span><Place project={project(l.project)} thing={l.title} /></>,
        open,
      }
    }
    case 'manager': {
      const m = r.manager
      const word = visible(agents.t('row.stoppedWhy', { why: cause(m.reason) }))
      return {
        kind: 'seat', icon: 'manager',
        title: t('managerKeepsStopping', { project: visible(project(m.project)), tries: num(m.tries) }),
        meta: <span className={`truncate ${TONE.hold}`} title={word}>{word}</span>,
        open,
      }
    }
    case 'findings': {
      const f = r.findings
      const said = t('suggested', { count: f.suggested })
      return {
        kind: 'decision', icon: kindIcon({ kind: 'review' }, 'you'),
        title: <><span className="font-mono">{f.name}</span> {visible(f.title)}</>, lang: contentLang(f.title),
        meta: (
          <>
            {f.blind && <Mark name="blind" label={intents.t('task.blindHint')} />}
            <span className="flex-none font-mono">{f.open.flatMap((k, i) => (k > 0 ? [`P${i + 1} ${k}`] : [])).join(' · ')}</span>
            {f.suggested > 0 && <Tip text={said}><span className="inline-flex flex-none items-center gap-0.5"><Icon name="agent" className="size-3.5" /><span aria-hidden>{num(f.suggested)}</span><span className="sr-only">{said}</span></span></Tip>}
            <Place project={project(f.project)} />
          </>
        ),
        open,
      }
    }
    case 'cut_off': {
      const c = r.machine
      return { kind: 'machine', level: 'warn', icon: 'machine', title: t('cutOff', { machine: visible(c.name), when: chat.when(r.since) }), meta: t('waitingAgents', { count: c.agents }), open }
    }
    case 'sign_in': {
      const s = r.signIn
      const machine = machines.get(s.machine) ?? s.machine
      return {
        kind: 'machine', level: 'warn', icon: 'machine',
        title: t('signIn', { harness: visible(s.harness), machine: visible(machine) }),
        meta: <><span>{t('agents', { count: s.agents })}</span><span className="truncate">{t('noControl')}</span></>,
        open,
      }
    }
    case 'quota': {
      const q = r.quota
      const machine = machines.get(q.machine) ?? q.machine
      return {
        kind: 'machine', level: 'warn', icon: 'machine',
        title: t('quota', { harness: visible(q.harness), machine: visible(machine) }),
        meta: <><span className="flex-none">{t('quotaAgents', { count: q.agents })}</span><span className="truncate">{t('goesOn')}</span></>,
        open,
      }
    }
    case 'failing':
      return { kind: 'machine', level: 'warn', icon: 'machine', title: t('failing'), meta: <span className="truncate" title={t('failingLog')}>{t('failingLog')}</span>, under: LOG, open }
    case 'message': {
      const m = r.message
      const first = m.record?.notice ? notice(m.record.notice, id => nameOf(names, id)) : m.record?.merged ? foundMerged(m.record.merged) : m.text.split('\n')[0]!
      const c = m.place.channel
      return {
        kind: 'message', icon: 'talk',
        title: visible(first), lang: contentLang(first),
        meta: (
          <>
            <span className="truncate font-semibold">{m.author.kind === 'agent' ? nameOf(names, m.author.agent) : m.author.kind === 'user' ? chat.t('you') : chat.t('workriver')}</span>
            <span className="unit">{c.kind === 'intent' ? nameOf(names, c.id) : t('projectChannel', { project: visible(project(c.id)) })}</span>
          </>
        ),
        open,
      }
    }
  }
}

const NO_MACHINES: Naming['machines'] = new Map()
/** What a row that has a page is about, in its own words. */
export function RowTitle({ r }: { r: InboxRow }) {
  const { project_titles, names } = useNeeds().data!
  const d = useDrawn(r, { titles: project_titles, names, machines: NO_MACHINES })
  return <>{d.title}{d.under && ` ${d.under}`}</>
}

function Row({ l, naming, read }: { l: Listed; naming: Naming } & Acts) {
  const { t, waited, when } = useAttentionText()
  const { row: r, settled } = l
  const act = useAct()
  const d = useDrawn(r, naming)
  const order = useContext(OrderContext)!
  // Nothing is left to do for it: it has no ground of its own.
  const quiet = settled || order.quiet(r)
  const picked = order.opened === r.key
  return (
    <li data-row={r.kind} data-id={r.key.slice(r.key.indexOf(':') + 1)}>
      {/* Where "Next" leads has an outline, and nothing that is heard: the button has its title. */}
      <div className={cn('irow-pair flex items-center gap-1', picked && PICKED, order.next?.key === r.key && 'outline -outline-offset-1 outline-(--mark)')} data-next={order.next?.key === r.key ? '' : undefined}>
        <button type="button" className="irow min-w-0" data-kind={quiet ? undefined : d.kind} data-level={quiet ? undefined : d.level} aria-current={picked ? 'page' : undefined} onClick={d.open}>
          <Icon name={d.icon} />
          <span className="title picked-title" lang={d.lang}>{d.title}</span>
          <span className="meta">
            {settled && <span className="flex-none font-semibold" data-done="">{t(l.here ? 'readHere' : 'settled')}</span>}
            {/* A quota that is back: nobody waits for it, and nothing is still to go on. */}
            {!(settled && r.kind === 'quota') && d.meta}
          </span>
          <Tip text={when(r.since)}><span className="age">{waited(r.since)}</span></Tip>
          {d.under && (
            <span className="meta top" title={d.under} lang={d.asks && contentLang(d.under)}>
              <span className={d.asks ? 'line-clamp-2 wrap-anywhere' : 'truncate font-mono'}>{d.under}</span>
              {d.asks && d.asks.more > 0 && <span className="flex-none">{t('more', { count: d.asks.more })}</span>}
            </span>
          )}
        </button>
        {r.kind === 'message' && !settled && <MarkRead m={r.message} act={act} done={() => read(r)} />}
      </div>
      {act.error !== null && <RefusalLine error={act.error} />}
    </li>
  )
}

function MarkRead({ m, act, done }: { m: Message; act: ReturnType<typeof useAct>; done: () => void }) {
  const { t } = useAttentionText()
  const c = m.place.channel
  return (
    <Tip text={t('markReadNote')}>
      <Button
        size="xs" variant="outline" className="mr-1 flex-none rounded-sm" disabled={act.busy}
        onClick={() => void act.run(() => markRead({ channel: c.kind, id: c.id, root: m.place.root ?? undefined }, m.pos)).then(r => r !== null && done())}
      >
        {t('markRead')}
      </Button>
    </Tip>
  )
}

// Which groups the user folded: the present page's own choice, of the same browser.
const FOLDED = 'workriver.inbox.folded'
type Folds = Partial<Record<Group, boolean>>
const readFolds = (): Folds => { try { return JSON.parse(localStorage.getItem(FOLDED) ?? '{}') ?? {} } catch { return {} } }

/** The rows in their groups, an empty group not drawn. Each group folds by its heading, which counts what waits. */
export function InboxList({ rows, titles, names, ...acts }: Omit<Naming, 'machines'> & { rows: Listed[] } & Acts) {
  const { t, num } = useAttentionText()
  useMinute(rows.length > 0)
  // Read once for all the rows, and only for a sign-in's or a quota's: they have the machine's id without its name.
  const all = useLive(rows.some(l => l.row.kind === 'sign_in' || l.row.kind === 'quota') ? 'needs:machines' : null, ['projects'], () => calls.machines())
  const machines = useMemo(() => new Map(all.data?.items.map(m => [m.id, m.name])), [all.data])
  const [folds, setFolds] = useState(readFolds)
  const fold = (g: Group, folded: boolean) => {
    const next = { ...folds, [g]: folded }
    setFolds(next)
    try { localStorage.setItem(FOLDED, JSON.stringify(next)) } catch { /* not remembered */ }
  }
  return GROUPS.map(g => {
    const mine = rows.filter(l => l.row.group === g)
    return mine.length > 0 && (
      <Collapsible key={g} asChild open={!folds[g]} onOpenChange={open => fold(g, !open)}>
        <section className="igroup" aria-labelledby={`inbox-${g}`} data-group={g}>
          <h3 className="mb-1 px-2.5 text-xs font-semibold text-ink-2">
            <CollapsibleTrigger id={`inbox-${g}`} className="group/ihead flex items-baseline gap-1.5 rounded-sm hover:text-ink">
              <Icon name="chev" className="size-3.5 self-center transition-transform group-data-[state=open]/ihead:rotate-90" />
              {t(`groups.${g}`)} <span className="font-normal">{num(mine.filter(l => !l.settled).length)}</span>
            </CollapsibleTrigger>
          </h3>
          <CollapsibleContent asChild>
            <ul className="flex flex-col gap-0.5">{mine.map(l => <Row key={l.row.key} l={l} naming={{ titles, names, machines }} {...acts} />)}</ul>
          </CollapsibleContent>
        </section>
      </Collapsible>
    )
  })
}
