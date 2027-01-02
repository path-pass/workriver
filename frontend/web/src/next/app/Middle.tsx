// The middle (page.md 1, 3.1, 11): what the left has picked. An intent's title line says where
// it runs; under it its flow (intents/), its code (code/) or its agents (agents/); a project's
// merges, to-dos, manager and schedules (projects/); the machines (machines/). The switch is remembered per
// browser, not per intent.
import { useState } from 'react'
import { Monitor } from 'lucide-react'
import { visible } from '@/content/visible'
import { cn } from '@/lib/utils'
import { contentLang } from '@/i18n'
import { remember } from '@/lib/storage'
import { keptText } from './kept'
import { Button } from '@/ui/primitives/button'
import * as calls from '../api/calls'
import { isNotHere, together } from '../api/client'
import { useLive } from '../api/useLive'
import { AgentsView } from '../agents/View'
import { Answer } from '../answer/Answer'
import { CodeView } from '../code/View'
import { Flow } from '../intents/Flow'
import { useEnded } from '../intents/detail/ended'
import { AddProject, IntentAct } from '../projects/acts'
import { Machines } from '../machines/Machines'
import { useCutOff } from '../machines/text'
import { Manager } from '../projects/Manager'
import { Merges } from '../projects/Merges'
import { NoIntents } from '../projects/NoIntents'
import { Schedules } from '../projects/Schedules'
import { useSchedules } from '../projects/schedule'
import { Todos } from '../projects/Todos'
import { useProjects } from '../projects/shared'
import { presentAttempt } from '../projects/sources'
import type { TaskState } from '../api/wire'
import { answerOf, PROJECT_VIEWS, type Address, type Answer as AnswerView, type IntentView, type ProjectView } from './address'
import { FailedRead, NotHere, Placeholder } from './frames'
import { CHOICE, TONE } from './roles'
import { go } from './route'
import { useAppText } from './text'

const INTENT_VIEW = 'workriver.next.intent-view'

/** The view of an intent: the address's; the flow for a task or a commit, which is shown there; else the one last chosen in this browser. */
export function intentView(a: Extract<Address, { kind: 'intent' }>): IntentView | AnswerView {
  const kept = keptText(INTENT_VIEW)
  return a.view ?? ((a.task ?? a.commit) === undefined && (kept === 'code' || kept === 'agents') ? kept : 'flow')
}

export function rememberIntentView(v: IntentView) {
  remember(INTENT_VIEW, v)
}

export function Middle({ address }: { address: Address }) {
  // One place for a project's and an intent's: an address that is put right from one to the other leaves the page as it is.
  const of = answerOf(address)
  if (of !== undefined && (address.kind === 'project' || address.kind === 'intent')) return <Answer key={of} address={address} />
  switch (address.kind) {
    case 'home':
      return <Home />
    case 'project':
      return <ProjectMiddle address={address} />
    case 'intent':
      return <IntentMiddle address={address} />
    case 'machines':
      return <MachinesMiddle machine={address.machine} />
    default:
      return <NotHere />
  }
}

/** The title line of the middle: what is shown, and its switch, under it where there is no room beside it. `waits`: how many wait for the user in the last choice; its words have their room beside it whether or not one does. */
function TitleLine({ children, choices, picked, pick, waits }: { children: React.ReactNode; choices?: readonly string[]; picked?: string; pick?: (c: string) => void; waits?: number }) {
  const { t } = useAppText()
  return (
    <div className="flex min-h-12 flex-none flex-wrap items-center gap-x-3 gap-y-1.5 border-b border-line px-5 py-2">
      <div className="flex min-w-0 flex-1 basis-32 items-center gap-1.5 text-sm">{children}</div>
      {choices && (
        <div className="flex flex-none items-center text-xs tabular-nums">
          <div role="tablist" className="flex rounded-sm bg-sunken p-0.5">
            {choices.map(c => (
              <button
                key={c}
                type="button"
                role="tab"
                aria-selected={picked === c}
                className={cn('rounded-[5px] px-2.5 py-1', picked === c ? cn(CHOICE, 'bg-surface shadow-[inset_0_-2px_0_var(--mark)]') : 'text-ink-2 hover:text-ink')}
                onClick={() => pick?.(c)}
              >
                {t(`views.${c}` as never)}
                {c === choices.at(-1) && !!waits && <span className={cn('font-normal', TONE.you)}>{'\u00a0· '}{t('waiting', { count: waits })}</span>}
              </button>
            ))}
          </div>
          {waits === 0 && <span className="invisible">{'\u00a0· '}{t('waiting', { count: 1 })}</span>}
        </div>
      )}
    </div>
  )
}

/** The order the flow's counts are read in: what moves first, what ended last. */
const COUNTED: readonly TaskState[] = ['doing', 'waiting', 'todo', 'delivered', 'answered', 'dropped']

/** The flow's counts by state (page.md 15 item 2): those there are, in a quiet line. */
export function Counts({ counts }: { counts: Partial<Record<TaskState, number>> }) {
  const { t } = useAppText()
  const shown = COUNTED.filter(s => (counts[s] ?? 0) > 0)
  if (shown.length === 0) return null
  return (
    <span className="ml-auto min-w-0 shrink-[9] truncate text-xs text-ink-2 tabular-nums" data-counts="">
      {shown.map(s => t(`counts.${s}`, { count: counts[s] })).join(' · ')}
    </span>
  )
}

/** No project picked: the start, or "pick a project"; from the page's one read of the projects. */
function Home() {
  const { t } = useAppText()
  const live = useProjects()
  const [adding, setAdding] = useState(false)
  if (live.error !== undefined && live.data === undefined) return <FailedRead error={live.error} retry={live.retry} />
  if (live.data === undefined) return <Placeholder />
  if (live.data.items.length > 0) return <p className="px-6 py-8 text-sm text-ink-2">{t('pickProject')}</p>
  return (
    <div className="mx-auto flex max-w-[60ch] flex-col gap-3 px-6 py-10" data-first-project="">
      <h2 className="text-xl font-[650]">{t('first.title')}</h2>
      <p className="text-sm text-ink-2">{t('first.lead')}</p>
      <div>
        <Button onClick={() => setAdding(true)}>{t('first.add')}</Button>
      </div>
      {adding && <AddProject open onOpenChange={o => !o && setAdding(false)} />}
    </div>
  )
}

function ProjectMiddle({ address }: { address: Extract<Address, { kind: 'project' }> }) {
  const { t } = useAppText()
  const live = useLive(`project:${address.project}`, ['projects'], () => calls.project(address.project))
  const view = (address.view ?? 'todos') as ProjectView
  const schedules = useSchedules(address.project, view === 'schedules')
  if (live.error !== undefined && live.data === undefined) return isNotHere(live.error) ? <NotHere /> : <FailedRead error={live.error} retry={live.retry} />
  return (
    <>
      <TitleLine choices={PROJECT_VIEWS} picked={view} pick={v => go({ ...address, view: v as ProjectView, schedule: undefined })} waits={schedules.data?.waiting.length ?? 0}>
        {live.data ? (
          <>
            <b className="min-w-0 truncate font-[650]" lang={contentLang(live.data.project.title)}>
              {visible(live.data.project.title)}
            </b>
            <span className="flex-none text-ink-2">· {t('project')}</span>
          </>
        ) : null}
      </TitleLine>
      <NoIntents project={address.project} />
      {view === 'todos' ? <Todos key={address.project} project={address.project} /> : view === 'merges' ? <Merges key={address.project} project={address.project} /> : view === 'schedules' ? <Schedules key={address.project} project={address.project} live={schedules} at={address.schedule} /> : <Manager key={address.project} project={address.project} />}
    </>
  )
}

function IntentMiddle({ address }: { address: Extract<Address, { kind: 'intent' }> }) {
  const { t } = useAppText()
  const live = useLive(`intent:${address.intent}`, ['work', 'merges', 'projects', 'agents'], async life => {
    const [parts, m] = await together([calls.intent(address.intent), calls.machines()])
    // An earlier attempt names its present one: the end of the chain of attempts after it.
    const present = parts.intent.state === 'abandoned' && parts.intent.project === address.project ? await presentAttempt(parts.intent, life) : undefined
    return { parts, machines: m.items, present }
  })
  // In every view of it: the flow's own read knows its tasks too.
  const of = live.data?.parts
  useEnded(address.intent, of && { intent: of.intent.state, team: of.team?.state })
  const [delegating, setDelegating] = useState(false)
  const cutOff = useCutOff()
  const view = intentView(address)
  if (live.error !== undefined && live.data === undefined) return isNotHere(live.error) ? <NotHere /> : <FailedRead error={live.error} retry={live.retry} />
  const d = live.data
  if (d && d.parts.intent.project !== address.project) return <NotHere />
  const i = d?.parts.intent
  const machine = i?.machine ? d!.machines.find(m => m.id === i.machine) : undefined
  const cut = cutOff(machine)
  return (
    <>
      <TitleLine
        choices={['flow', 'code', 'agents']}
        picked={view}
        pick={v => {
          rememberIntentView(v as IntentView)
          go({ ...address, view: v as IntentView, task: undefined, commit: undefined, line: undefined, agent: undefined })
        }}
      >
        {i && (
          <>
            <span className="flex-none font-mono text-xs text-ink-2">i{i.no}</span>
            <b className="min-w-0 truncate font-[650]" lang={contentLang(i.title)}>
              {visible(i.title)}
            </b>
            <span className="flex-none text-ink-2">·</span>
            {i.machine ? (
              <button type="button" className="inline-flex flex-none items-center gap-1 font-mono text-xs text-ink underline decoration-dotted underline-offset-[3px]" onClick={() => go({ kind: 'machines', machine: i.machine! })}>
                <Monitor aria-hidden size={12} strokeWidth={1.5} />
                {t('on', { machine: machine ? visible(machine.name) : i.machine.slice(0, 8) })}
              </button>
            ) : (
              <span className="flex-none text-xs text-ink-2 italic">{t('noMachine')}</span>
            )}
            {cut && <span className={cn('flex-none text-xs', TONE.hold)} data-cut-off="">{cut}</span>}
            {machine?.connected && <span className="flex-none text-xs text-ink-2">{t('connected')}</span>}
            {view === 'flow' && d!.parts.task_counts && <Counts counts={d!.parts.task_counts} />}
          </>
        )}
      </TitleLine>
      {d && d.present && (
        <p className="flex items-center gap-2 border-b border-line bg-sunken px-5 py-2 text-xs text-ink-2" data-earlier="">
          {t('earlier')}
          <button type="button" className="text-you-ink underline underline-offset-2" onClick={() => go({ kind: 'intent', project: address.project, intent: d.present!.id })}>
            {t('present', { name: `i${d.present.no}` })}
          </button>
        </p>
      )}
      {cut && i!.state === 'delegated' && (!d!.parts.team || d!.parts.team.state === 'starting') && (
        <p className="border-b border-line bg-sunken px-5 py-2 text-xs text-ink-2" data-waits-for="">
          {t('waitsFor', { machine: visible(machine!.name), intent: `i${i!.no}` })}
        </p>
      )}
      {!d ? (
        <Placeholder />
      ) : i!.state === 'draft' ? (
        <div className="flex flex-col items-start gap-3 px-6 py-8" data-not-delegated="">
          <p className="text-sm text-ink-2">{t('delegateToStart')}</p>
          <Button onClick={() => setDelegating(true)}>{t('delegate')}</Button>
          {delegating && <IntentAct act="delegate" intent={i!} machines={d.machines} onClose={() => setDelegating(false)} />}
        </div>
      ) : view === 'flow' ? (
        <Flow key={address.intent} address={address} parts={d.parts} />
      ) : view === 'agents' ? (
        <AgentsView key={address.intent} address={address} parts={d.parts} machines={d.machines} />
      ) : (
        <CodeView key={`${address.intent}:${address.line}:${address.commit}`} address={address} parts={d.parts} />
      )}
    </>
  )
}

function MachinesMiddle({ machine }: { machine?: string }) {
  const { t } = useAppText()
  return (
    <>
      <TitleLine>
        <b className="font-[650]">{t('machines')}</b>
      </TitleLine>
      <Machines open={machine} />
    </>
  )
}
