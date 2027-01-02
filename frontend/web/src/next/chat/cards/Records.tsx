// The cards that are only shown (page.md 8.1), each by its record's kind, with what the record
// carries. Text another wrote (a title, a handoff) goes through the one
// Markdown renderer (MessageText) or `visible`. Where what happened is only in the service's
// sentence (an intent ended, a merge, an agent's event, a to-do started) that sentence is the
// line, its ids drawn as chips.
import { useContext, type ReactNode } from 'react'
import { visible } from '@/content/visible'
import type { Address } from '../../app/address'
import { TONE } from '../../app/roles'
import { answerable, go, goToAnswer, goToMessage, goToTask, goToView } from '../../app/route'
import { ShowWork } from '../../app/showConversation'
import type { Message } from '../../api/messages'
import type { Audience, RecordKind, Said, TaskCard } from '../../api/wire'
import { useNotice } from '../../agents/text'
import { asksForApproval, asksForMerge, gateResult, kindName } from '../../intents/kinds'
import { useIntentText } from '../../intents/text'
import { RulesContext, useWaits } from '../../projects/rules'
import { useProjectsText } from '../../projects/text'
import { MessageText } from '../Message'
import { NotHere, RefsContext, Unnamed } from '../refs'
import { SaidLine } from '../StateLine'
import { useChatText, useFoundMerged } from '../text'
import { CardPlace, type Carded } from './Card'
import { ApprovalCard } from './Approval'
import { QuestionCard } from './Asked'
import { RunCard, SuggestedCard } from './Schedule'

/** A task's page name (`i14#12`), with the conversation's intent number when it has one. */
export function useTaskName(task: { no: number }): string {
  const { intentNo } = useContext(CardPlace)
  return `${intentNo ?? ''}#${task.no}`
}

/** An agent by its name in this conversation, or `Unnamed`. */
export function AgentName({ id }: { id: string }) {
  const lookup = useContext(RefsContext)!
  const a = lookup.agents?.get(id)
  return a ? <b className="font-mono font-[600] text-ink">{visible(a.name)}</b> : <Unnamed id={id} />
}

export function Head({ children }: { children: ReactNode }) {
  return <div className="flex min-w-0 flex-wrap items-baseline gap-x-1.5 text-xs text-ink-2" data-head-line="">{children}</div>
}

/** `to`: an address, or the act that goes there; `work`: it leads to the middle, not to a message. */
export function Link({ to, work = true, children }: { to: Address | (() => void); work?: boolean; children: ReactNode }) {
  const show = useContext(ShowWork)
  return (
    <button type="button" className="self-start text-xs text-you-ink underline underline-offset-2" onClick={e => {
      // WebKit gives a button that is pressed no focus, and a window it opens could not give it back.
      e.currentTarget.focus()
      if (typeof to === 'function') to()
      else go(to)
      if (work) show()
    }}>
      {children}
    </button>
  )
}

/**
 * A suggested change of the project's rules: for which text, whether it still waits, and why. It is
 * answered on its page or in the rules' window, where the whole change is shown.
 */
function Suggested({ m, audience }: { m: Carded; audience: Audience }) {
  const { t } = useChatText()
  const { t: of } = useProjectsText()
  const { open } = useContext(RulesContext)
  const waits = useWaits(m.project, m.record.id)
  return (
    <>
      <Head>
        <span className="text-ink">{t(`card.rules.${audience}`)}</span>
        {waits && <span className={TONE.you}>· {of('schedules.became.waits')}</span>}
      </Head>
      <MessageText m={m} />
      <Link work={waits} to={() => (waits ? goToAnswer(answerable(m)) : open(m.project, audience))}>{t(waits ? 'card.gate.answer' : 'card.gate.see')}</Link>
    </>
  )
}

export function Shown({ m, kind }: { m: Carded; kind: RecordKind }) {
  const { t } = useChatText()
  const notice = useNotice()
  const foundMerged = useFoundMerged()
  const r = m.record
  switch (kind) {
    case 'task':
    case 'assigned':
    case 'delivered':
    case 'gate':
    case 'gate_answered':
    case 'task_noted':
    case 'task_dropped':
    case 'task_held':
      return r.task ? <TaskEvent m={m} kind={kind} task={r.task} /> : <Hidden m={m} />
    case 'finding':
    case 'finding_noted':
    case 'finding_decided': {
      // The review's thread, when this is in it: workriver's own notice of an addition is in the thread of a task the finding caused.
      const root = kind === 'finding_noted' && m.author.kind === 'system' ? undefined : (m.place.root ?? undefined)
      return r.finding ? (
        <Head>
          {kind === 'finding' ? <>
            <span className="font-mono text-ink">{visible(r.finding.name)}</span>
            <span>· {t(`card.finding.state.${r.finding.state}`)}</span>
          </> : <span className="text-ink">{t(kind === 'finding_noted' ? 'card.finding.added' : 'card.finding.decided', { name: visible(r.finding.name) })}</span>}
          <Link to={() => goToTask(m.project, { id: r.finding!.task, intent: m.place.channel.id, root, finding: r.finding!.id })}>{t('card.finding.see')}</Link>
        </Head>
      ) : (
        <Hidden m={m} />
      )
    }
    case 'line':
    case 'team':
      return (
        <>
          <Head>{t(`card.${kind}`)}</Head>
          <MessageText m={m} />
        </>
      )
    // One line each, the service's sentence: its ids (the successor, the agent) are chips.
    case 'intent':
      return <MessageText m={m} />
    // The manager's suggestion to the user; workriver's own word on a version is its sentence.
    case 'rules':
      return r.rules && m.author.kind === 'agent' ? <Suggested m={m} audience={r.rules.audience} /> : <MessageText m={m} />
    case 'schedule':
      return <RunCard m={m} />
    // The manager's suggestion to the user; workriver's own word on the answer is its sentence.
    case 'schedule_suggestion':
      return r.schedule && m.author.kind === 'agent' ? <SuggestedCard m={m} state={r.schedule.state} /> : <MessageText m={m} />
    case 'todo':
      return (
        <>
          <MessageText m={m} />
          {r.todo && r.todo.intent !== null && <Link to={{ kind: 'intent', project: m.project, intent: r.todo.intent }}>{t('card.openIntent')}</Link>}
        </>
      )
    case 'merge_request':
    case 'merge_result':
      return (
        <>
          <Head>{t(`card.${kind}`)}</Head>
          <MessageText m={m} />
          <Link to={{ kind: 'project', project: m.project, view: 'merges' }}>{t('card.merges')}</Link>
        </>
      )
    // As text, not Markdown: it holds the names of a branch and a machine.
    case 'found_merged':
      return <div className="min-w-0 break-words text-xs">{visible(r.merged ? foundMerged(r.merged) : m.text)}</div>
    case 'agent':
      return (
        <>
          <MessageText m={r.notice ? { ...m, text: notice(r.notice), long: false } : m} />
          <Link to={() => goToView(agentAddress(m, r.id))}>{t('card.openAgent')}</Link>
        </>
      )
    case 'delivery_failed':
      return r.failed ? <Failed m={m} said={r.failed.said} card={r.failed.card} /> : <Hidden m={m} />
    case 'approval':
      return r.approval ? <ApprovalCard m={m} a={r.approval} /> : <Hidden m={m} />
    case 'question':
      return r.question ? <QuestionCard m={m} q={r.question} /> : <MessageText m={m} />
    default:
      // A kind added to RecordKind with no arm does not compile; one the service sends that the
      // page does not know is a fault, not an empty card.
      throw new Error(`a card of an unknown record kind: ${kind satisfies never}`)
  }
}

/** A record the reader may not read: its kind's words and its id, "not here". */
function Hidden({ m }: { m: Carded }) {
  const { t } = useChatText()
  return (
    <Head>
      <span>{t(`card.kind.${m.record.kind}`)}</span>
      <NotHere id={m.record.id} />
    </Head>
  )
}

function agentAddress(m: Message, agent: string): Address {
  const c = m.place.channel
  return c.kind === 'intent' ? { kind: 'intent', project: m.project, intent: c.id, view: 'agents', agent } : { kind: 'project', project: m.project, view: 'manager' }
}

/** A task's event: made (a thread's root), assigned, delivered, a gate waiting, a gate answered. */
function TaskEvent({ m, kind, task }: { m: Carded; kind: 'task' | 'assigned' | 'delivered' | 'gate' | 'gate_answered' | 'task_noted' | 'task_dropped' | 'task_held'; task: TaskCard }) {
  const { t } = useChatText()
  const name = useTaskName(task)
  const intents = useIntentText()
  const title = visible(task.title)
  const open = () => goToTask(m.project, { id: task.id, intent: task.intent, root: task.thread_root })
  // Of a gate: where it stands, with what it was answered.
  const outcome = task.result === null ? t(`head.states.${task.state}`) : t('ask.answered', {
    given: task.picked !== undefined ? visible(task.picked)
      : asksForApproval(task) || asksForMerge(task) ? gateResult(intents.t, task, task.result) : t(`card.gate.${task.result}`),
  })
  switch (kind) {
    case 'task':
      return (
        <Head>
          <span className="font-mono text-ink">{name}</span>
          <span>
            {kindName(intents.t, task)}: <span className="text-ink">{title}</span>
          </span>
          {task.kind !== 'gate' && <span>· {task.agent === null ? t('card.notAssigned') : <>{t('card.assignedTo')} <AgentName id={task.agent} /></>}</span>}
          <Link to={open}>{t('card.gate.see')}</Link>
        </Head>
      )
    // Whom this notice told, not who has the task now: it may have been assigned again since.
    case 'assigned':
      return (
        <Head>
          <span className="font-mono text-ink">{name}</span>
          <span>{t('card.assignedTo')} <AgentName id={(m.recipient ?? '').replace(/^agent:/, '')} /></span>
        </Head>
      )
    case 'delivered': {
      // What it counted, written with it: nothing recorded since changes the line.
      const { passed, failed, p1, p2, p3 } = task.counted ?? { passed: 0, failed: 0, p1: 0, p2: 0, p3: 0 }
      const found = p1 + p2 + p3
      const byLevel = Object.entries({ P1: p1, P2: p2, P3: p3 }).filter(([, n]) => n > 0).map(([l, n]) => `${l} ${n}`).join(', ')
      return (
        <Head>
          <span className="font-mono text-ink">{name}</span>
          {task.agent !== null && <span>{t('card.deliveredBy')} <AgentName id={task.agent} /></span>}
          {task.kind === 'review' && task.reviewed_sha !== null && <span className="font-mono">· {task.reviewed_sha.slice(0, 8)}</span>}
          {(task.kind === 'review' || (task.kind === 'tests' && found > 0)) && <span>· {t('card.findings', { count: found })}{byLevel && `: ${byLevel}`}</span>}
          {passed + failed > 0 && <span>· {t('card.checks', { passed, failed })}</span>}
          {/* The note and the findings are in the task's panel (page.md 3.2). */}
          <Link to={open}>{t('card.result')}</Link>
        </Head>
      )
    }
    // What it asks, its answers and the form are on its page and in its panel (page.md 5.1a).
    case 'gate':
      return (
        <Head>
          <span className="font-mono text-ink">{name}</span>
          <span>
            {kindName(intents.t, task)}: <span className="text-ink">{title}</span>
          </span>
          <span className={task.state === 'waiting' ? TONE.you : undefined} data-gate-state={task.state}>· {outcome}</span>
          <Link to={task.state === 'waiting' ? () => goToAnswer({ ...answerable(m), task: task.id }) : open}>{t(task.state === 'waiting' ? 'card.gate.answer' : 'card.gate.see')}</Link>
        </Head>
      )
    case 'gate_answered':
      return (
        <Head>
          <span className="font-mono text-ink">{name}</span>
          <span>· {outcome}</span>
          <Link to={open}>{t('card.gate.see')}</Link>
        </Head>
      )
    // The gate: whom its answer goes to is not said here, for it is known only when it is answered.
    case 'task_held':
      return (
        <Head>
          <span className="font-mono text-ink">{name}</span>
          <span>
            {kindName(intents.t, task)}: <span className="text-ink">{title}</span>
          </span>
          <span>· {t('card.task_held')}</span>
          <Link to={open}>{t('card.gate.see')}</Link>
        </Head>
      )
    // What was added, and why it was dropped, are in its panel.
    case 'task_noted':
    case 'task_dropped':
      return (
        <Head>
          <span className="font-mono text-ink">{name}</span>
          <span>· {t(`card.${kind}`)}</span>
          <Link to={open}>{t('card.gate.see')}</Link>
        </Head>
      )
  }
}

/** Something sent that did not get through (8.1): what it was, how it ended (section 9), and where it is. */
function Failed({ m, said, card }: { m: Carded; said: Said; card: string | null }) {
  const { t } = useChatText()
  const at = said.kind === 'message' ? m.record.id : said.kind === 'answer' ? card : null
  return (
    <>
      <Head>
        <span>
          {t(`card.failed.${said.kind}`)} <AgentName id={said.agent} />
        </span>
      </Head>
      <SaidLine m={m} s={said} quiet={m.recipient !== 'human'} />
      {at !== null && <Link to={() => goToMessage({ ...m, id: at })} work={false}>{t('card.goTo')}</Link>}
    </>
  )
}
