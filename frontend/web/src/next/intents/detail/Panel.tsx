// The picked task's panel under the flow (page.md 5.1a): its own read, live on its record, its
// gate's answers and what became of them; its place is there at once, its text when read; "not here" for one the reader
// may not read or of another intent.
import { useContext, useEffect, useMemo } from 'react'
import { visible } from '@/content/visible'
import { Button } from '@/ui/primitives/button'
import { idle, written } from '../../agents/line'
import { useAgentsText, useCause } from '../../agents/text'
import * as calls from '../../api/calls'
import { isNotHere } from '../../api/client'
import { useLive } from '../../api/useLive'
import type { Decider, IntentState, Line, TaskDetail, TaskRow, TeamState } from '../../api/wire'
import { format, type Address } from '../../app/address'
import { FailedRead, NotHere, Placeholder } from '../../app/frames'
import { go } from '../../app/route'
import { ShowConversation } from '../../app/showConversation'
import { SharedNeeds } from '../../attention/shared'
import { useAgents } from '../../chat/agents'
import { AskHead } from '../../chat/cards/Approval'
import { RefsContext, type Lookup } from '../../chat/refs'
import { useEscape } from '../../lib/escape'
import { useWaited } from '../../lib/waited'
import { commitsOf, copyOf, ownersOf, useCommits, type Commits } from '../commits'
import { asksUser, taskName } from '../graph'
import { useIntentText } from '../text'
import { AnswersContext } from './answers'
import type { Made } from './Commits'
import { useEnded } from './ended'
import { unitOf } from './shapes'
import { Detail } from './TaskDetail'

const KINDS = ['work', 'inputs'] as const
// What became of a gate's answer is a delivery's, in words that also say how its agent and that
// agent's machine are (page.md 14.3: a view names every kind of what it draws).
const GATE_KINDS = [...KINDS, 'deliveries', 'agents', 'projects'] as const

type IntentAddress = Extract<Address, { kind: 'intent' }>

/** What is around a task, as its intent's own reads have it. `commits`: of the open lines. */
interface Around { intentNo: number; decider: Decider; intent: IntentState; team: TeamState | undefined; lines: Line[]; rows: TaskRow[] | undefined; commits?: Commits; failed?: { error: unknown; retry: () => void } }

/** A task's own read with what is drawn of it: for its panel, and for a gate's page. */
export function useTask(address: Pick<IntentAddress, 'project' | 'intent'>, task: string, { intentNo, decider, intent, team, lines, rows, commits, failed }: Around) {
  // Not known while the intent's tasks are not read, or could not be: it may be a gate.
  const kind = rows?.find(r => r.id === task)?.kind ?? 'gate'
  const read = useLive(`task-panel:${task}`, kind === 'gate' ? GATE_KINDS : KINDS, () => calls.taskWhole(task))
  const agents = useAgents(address.project, address.intent).byId
  // A gate this page found over after an answer no reply came for: drawn so until this read is as new.
  const { sent, stop } = useContext(AnswersContext)!
  const found = sent[task]?.delivery
  const own = read.data?.task
  useEnded(address.intent, { intent, team }, own && [own])
  const stale = own?.state === 'waiting' && found?.step === 'over'
  const caught = own !== undefined && !stale && found?.step === 'over'
  useEffect(() => { if (caught) stop(task) }, [caught, stop, task])
  const names = read.data?.names
  const lookup = useMemo<Lookup>(() => ({ project: address.project, names, agents }), [address.project, names, agents])
  const t = stale ? found.gate : own
  // Its own commits, and those of the task it reviews; a merge gate's line's. A closed line's are read here alone.
  const mine = t?.kind === 'gate' && !t.merge ? undefined : t
  const reviewed = t && rows?.find(r => r.id === t.reviews)
  const older = useCommits(`task:${task}`, lines.filter(l => l.state !== 'open' && (l.id === mine?.line || l.id === reviewed?.line)), rows)
  const owner = useMemo(() => ownersOf(rows ?? [], intentNo), [rows, intentNo])
  const madeBy = (r: TaskRow | undefined): Made | undefined => {
    const line = lines.find(l => l.id === r?.line)
    return line && !failed ? { list: rows && commitsOf(r, line.state === 'open' ? commits : older, owner), line } : undefined
  }
  const made = { own: madeBy(mine), reviewed: madeBy(reviewed) }
  // A merge gate's line: what the copy has of it, anew for another branch or base. What goes into what is the gate's own read.
  const into = t?.merge
  const there = useLive(into ? `gate-code:${t.line}:${into.branch}:${into.base}` : null, ['code', 'projects'], () => calls.lineCode(t!.line))
  const merging = into && { line: t.line, intentNo, copy: copyOf(commits?.get(t.line) ?? older?.get(t.line), there.data) }
  // Commits that came after the panel is drawn would move what stands under them.
  const reading = (t?.reviews && !rows && !failed) || Object.values(made).some(m => m && m.list === undefined) || (into && there.data === undefined && there.error === undefined)
  const drawn = useWaited() || !reading
  const elsewhere = t !== undefined && t.intent !== address.intent
  return {
    t, agents, lookup,
    /** Drawn in its place while there is nothing of it to draw. */
    instead: t !== undefined && !elsewhere && drawn ? undefined : elsewhere || (!t && isNotHere(read.error)) ? <NotHere /> : !t && read.error !== undefined ? <FailedRead error={read.error} retry={read.retry} /> : <Placeholder />,
    shown: t && { ...unitOf(t, { project: address.project, intentNo, rows, lines, agents, names, decider, intent, team }), made, merging },
  }
}

export function TaskPanel({ address, task, narrow, ...around }: Around & { address: IntentAddress; task: string; narrow: boolean }) {
  const { t: text, when, lang } = useIntentText()
  const { t: say } = useAgentsText()
  const cause = useCause()
  const { intentNo, rows, failed } = around
  // Unpicked, the channel is back on the right, whatever was there; the flow stays, whatever view is kept.
  const close = () => go({ kind: 'intent', project: address.project, intent: address.intent, view: 'flow' })
  useEscape('panel', close)
  const { t, agents, lookup, instead, shown } = useTask(address, task, around)
  if (instead !== undefined || t === undefined || shown === undefined)
    return (
      <div className="flex min-h-0 flex-1 items-start overflow-y-auto bg-surface" data-task-panel="">
        <div className="min-w-0 flex-1">{instead}</div>
        <Button variant="ghost" size="xs" className="m-2 flex-none" onClick={close} data-close="">{text('task.close')}</Button>
      </div>
    )
  const agent = t.agent === null ? undefined : agents?.get(t.agent)
  const rests = agent?.state === 'idle' ? idle(agent) : undefined
  return (
    <RefsContext.Provider value={lookup}>
      {/* The intent's tasks could not be read: what names one here has its id alone. */}
      {failed && <div className="flex-none border-b border-line bg-surface"><FailedRead {...failed} /></div>}
      <Detail
        key={t.id}
        {...shown}
        waits={t.state === 'doing' && <Waits t={t} gates={t.after.flatMap(id => (rows ?? []).filter(r => r.id === id && asksUser(r)))} name={r => taskName(intentNo, r)} pick={task => go({ kind: 'intent', project: address.project, intent: address.intent, task })} idle={rests && say(rests.key as never, written({ ...rests.values, since: when(agent!.state_since_ms) }, lang, cause))} open={card => go({ ...address, thread: undefined, talk: undefined, right: undefined, message: card })} />}
        link={new URL(format({ kind: 'intent', project: address.project, intent: address.intent, task }), window.location.href).href}
        finding={address.finding}
        // A finding of this review folded or unfolded is no new place, and its conversation stays.
        onPick={(to, finding) => (to === t.id ? go({ ...address, finding }) : go({ kind: 'intent', project: address.project, intent: address.intent, task: to, finding }))}
        onClose={close}
        narrow={narrow}
      />
    </RefsContext.Provider>
  )
}

/**
 * The request its agent waits on, from "needs you"'s own read: one its agent asked in this task's
 * thread, by where its card is. Not by the task "needs you" names, which is what the agent does
 * now: a request asked for another task, or in a channel, is not this one's. Without one, the
 * `gates` it comes after that wait for the user; without either, that its agent is `idle` on it, in its line's words.
 */
function Waits({ t, gates, name, pick, idle, open }: { t: TaskDetail; gates: TaskRow[]; name: (r: TaskRow) => string; pick: (task: string) => void; idle?: string; open: (card: string) => void }) {
  const { t: text } = useIntentText()
  const show = useContext(ShowConversation)
  const asked = (useContext(SharedNeeds)?.data?.approvals ?? []).filter(x => x.agent === t.agent)
  const cards = asked.map(x => x.approval.card)
  const read = useLive(cards.length > 0 ? `cards:${cards.join()}` : null, [], () => Promise.all(cards.map(c => calls.message(c))))
  const at = read.data?.findIndex(m => m.message.place.root === t.thread_root) ?? -1
  const a = asked[at]
  if (!a && gates.length > 0)
    return (
      <span className="flex min-w-0 items-baseline gap-1.5 overflow-x-auto text-you-ink">
        {text('task.waits')} {gates.map(g => <button key={g.id} type="button" className="font-mono underline underline-offset-2" onClick={() => pick(g.id)}>{name(g)}</button>)}
      </span>
    )
  if (!a) return idle === undefined ? null : <span className="min-w-0 truncate text-ink-2" title={idle}>{idle}</span>
  return (
    <span className="flex min-w-0 items-center gap-1 text-you-ink">
      <span className="min-w-0 truncate"><b className="font-mono font-[600]">{visible(a.agent_name)}</b> <AskHead kind={a.approval.kind} /></span>
      <span>·</span>
      <button
        type="button"
        className="flex-none underline underline-offset-2"
        onClick={() => {
          open(a.approval.card)
          show()
        }}
      >
        {text('task.openCard')}
      </button>
    </span>
  )
}
