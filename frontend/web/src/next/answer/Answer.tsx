// The page of one thing to answer or to read (page.md 5.4): a gate, by its task; a question, an
// approval, a suggested change of the rules or a report, by its message. Where it is and what it is
// called is read, never taken from the address, which is put right by it. What is in a block is what
// its panel or its card draws.
import { useContext, useEffect, useMemo, useState } from 'react'
import { visible } from '@/content/visible'
import { headingText } from '@/content/first'
import { contentLang } from '@/i18n'
import { useNotice } from '../agents/text'
import { useAct } from '../api/act'
import * as calls from '../api/calls'
import { isNotHere, together } from '../api/client'
import { formOf } from '../api/harness'
import type { Message } from '../api/messages'
import { useLive } from '../api/useLive'
import type { Approval as Request, IntentOne, Project, QuestionCard, TaskRow } from '../api/wire'
import type { Address } from '../app/address'
import { FailedRead, NotHere, Placeholder, RefusalLine } from '../app/frames'
import { answerable, go, goToAnswer, goToTask } from '../app/route'
import { useAttentionText } from '../attention/text'
import { useAgents } from '../chat/agents'
import { Asks, AskTitle, Reply, useAsked } from '../chat/cards/Approval'
import { Background, QuestionReply } from '../chat/cards/Asked'
import type { Carded } from '../chat/cards/Card'
import { AgentName } from '../chat/cards/Records'
import { useWritten } from '../chat/cards/written'
import { useSeen } from '../chat/Channel'
import { ListedRow, MessageText, SeenContext } from '../chat/Message'
import { Opened, OpenedContext } from '../chat/opened'
import { Refs, RefsContext, type Lookup } from '../chat/refs'
import { useCalled, useChatText, useFoundMerged } from '../chat/text'
import { useCommits } from '../intents/commits'
import { useEnded } from '../intents/detail/ended'
import { useTask } from '../intents/detail/Panel'
import { agentName } from '../intents/detail/shapes'
import { GateAsked, GateGives } from '../intents/detail/TaskDetail'
import { kindIcon, kindName } from '../intents/kinds'
import { useIntentText } from '../intents/text'
import { Changes } from '../projects/Changes'
import { RulesContext } from '../projects/rules'
import { SuggestionButtons } from '../projects/RulesTabs'
import { Next } from './Next'
import { Block, Keeps, Page, type Frame } from './Page'
import { Talk } from './Talk'
import { useAnswerText } from './text'

type At = Extract<Address, { kind: 'project' | 'intent' }>

export function Answer({ address }: { address: At }) {
  return address.kind === 'intent' && address.task !== undefined ? <GateRead address={address} task={address.task} /> : <MessageRead address={address} id={address.of!} />
}

function Unread({ error, retry }: { error: unknown; retry: () => void }) {
  return error === undefined ? <Placeholder /> : isNotHere(error) ? <NotHere /> : <FailedRead error={error} retry={retry} />
}

/** The gate's intent and its tasks, by the gate. */
function GateRead({ address, task }: { address: Extract<At, { kind: 'intent' }>; task: string }) {
  const live = useLive(`answer:${task}`, ['work', 'merges', 'projects', 'agents'], async () => {
    const { intent: id } = await calls.task(task)
    const [parts, rows] = await together([calls.intent(id), calls.tasks(id)])
    return { parts, rows, project: (await calls.project(parts.intent.project)).project }
  })
  const d = live.data
  useEffect(() => {
    if (d && (d.project.id !== address.project || d.parts.intent.id !== address.intent)) go({ ...address, project: d.project.id, intent: d.parts.intent.id }, true)
  }, [d, address])
  return d ? <Gate task={task} {...d} /> : <Unread {...live} />
}

function Gate({ task, parts, rows, project }: { task: string; parts: IntentOne; rows: TaskRow[]; project: Project }) {
  const { t, when } = useIntentText()
  const { t: say } = useAnswerText()
  const { intent, team, lines } = parts
  const at = { project: project.id, intent: intent.id }
  const stands = { intent: intent.state, team: team?.state }
  useEnded(intent.id, stands, rows)
  const commits = useCommits(intent.id, useMemo(() => (lines ?? []).filter(l => l.state === 'open'), [lines]), rows)
  const { t: gate, lookup, instead, shown } = useTask(at, task, { ...stands, intentNo: intent.no, decider: intent.findings, lines: lines ?? [], rows, commits })
  if (instead !== undefined || !gate || !shown) return instead
  if (gate.kind !== 'gate') return <NotHere />
  const { unit, n, merging } = shown
  const waiting = n.state === 'waiting' ? rows.filter(r => r.state === 'todo' && r.after.includes(task)).length : 0
  const { times } = n
  return (
    <RefsContext.Provider value={lookup}>
      <Page
        of={task} project={project} intent={intent} name={n.name} back={() => goToTask(project.id, { id: task, intent: intent.id })}
        talk={waits => <Talk of={task} at={{ ...at, root: gate.thread_root, intentNo: `i${intent.no}`, task }} waits={waits} open={intent.state === 'delegated'} besides={[gate.thread_root]} />}
        icon={kindIcon(n.its, 'you')} kind={kindName(t, n.its)} title={<span lang={contentLang(n.title)}>{visible(n.title)}</span>}
        input={{
          beside: times && [times.you ? t('task.you') : visible(times.by ?? ''), when(Date.parse(times.made))].join(' · '),
          body: <>
            {!merging && n.branch !== undefined && <p className="mb-1 font-mono text-xs text-ink-2">{visible(n.branch)}</p>}
            <GateAsked unit={unit} n={n} merging={merging} onPick={(id, finding) => go({ kind: 'intent', ...at, task: id, finding })} />
          </>,
        }}
        output={{ yours: n.state === 'waiting', beside: waiting > 0 && say('waiting', { count: waiting }), body: <GateGives unit={unit} n={n} merging={merging} /> }}
      />
    </RefsContext.Provider>
  )
}

/** What a message's row of its conversation is read again for (Channel.tsx). */
const KINDS = ['chat', 'deliveries', 'agents', 'work', 'inputs', 'projects'] as const

function MessageRead({ address, id }: { address: At; id: string }) {
  const live = useLive(`answer:${id}`, KINDS, async () => {
    const { message: m, names } = await calls.message(id)
    const { kind, id: channel } = m.place.channel
    const [project, intent] = await together([calls.project(m.project), kind === 'intent' ? calls.intent(channel) : Promise.resolve(undefined)])
    return { m, names, project: project.project, parts: intent }
  })
  const d = live.data
  const at = d ? answerable(d.m) : undefined
  // Another place than the address names; or the conversation is led to this message, and not in its thread.
  const astray = at !== undefined && (at.project !== address.project || at.intent !== (address.kind === 'intent' ? address.intent : undefined) || (address.message === id && address.thread !== at.thread))
  useEffect(() => {
    if (astray) goToAnswer(at!, { right: address.right, replace: true })
  })
  const [opened] = useState(() => new Opened())
  const agents = useAgents(at?.project ?? address.project, at ? at.intent : address.kind === 'intent' ? address.intent : undefined).byId
  const lookup = useMemo<Lookup>(() => ({ project: d?.project.id ?? '', names: d?.names, agents }), [d, agents])
  const intent = d?.parts?.intent
  useEnded(intent?.id ?? '', intent && { intent: intent.state, team: d!.parts!.team?.state })
  if (!d || !at) return <Unread {...live} />
  const { m, project } = d
  const { record: r } = m
  const frame: Frame = {
    of: id, project, intent,
    back: () => go({ ...address, view: undefined, of: undefined }),
    talk: waits => (
      <Talk
        of={id} at={{ project: project.id, intent: intent?.id, intentNo: intent && `i${intent.no}`, root: m.place.root ?? id }} waits={waits} open={!intent || intent.state === 'delegated'}
        asker={r?.approval?.agent ?? (m.author.kind === 'agent' ? m.author.agent : undefined)} besides={[id, r?.question?.answer?.id]}
      />
    ),
  }
  const card = m as Carded
  return (
    <RefsContext.Provider value={lookup}>
      <OpenedContext.Provider value={opened}>
        {r?.question ? <Question m={card} q={r.question} frame={frame} />
          : r?.approval ? <Approval m={card} drawn={r.approval} frame={frame} />
          : r?.rules && m.author.kind === 'agent' ? <Rules m={card} audience={r.rules.audience} frame={frame} />
          : <Report m={m} frame={frame} />}
      </OpenedContext.Provider>
    </RefsContext.Provider>
  )
}

/** Who asks, with a worker's role, and when. */
function useBy(agent: string, at: string): string {
  const { when } = useChatText()
  const lookup = useContext(RefsContext)!
  const called = useCalled()
  const a = lookup.agents?.get(agent)
  return [a ? called(a.name, a.role) : visible(agentName(agent, lookup)), when(Date.parse(at))].join(' · ')
}

function Question({ m, q, frame }: { m: Carded; q: QuestionCard; frame: Frame }) {
  const { t } = useAnswerText()
  const { title } = q.questions[0]!
  return (
    <Page
      {...frame} icon="talk" kind={t('kind.question')} title={<span lang={contentLang(title)}>{visible(title)}</span>}
      input={{ beside: useBy(m.record.id, q.at), body: <Background m={m} q={q} /> }}
      output={{ yours: q.state === 'open', body: <QuestionReply m={m} q={q} titled /> }}
    />
  )
}

function Approval({ m, drawn, frame }: { m: Carded; drawn: Request; frame: Frame }) {
  const { t } = useAnswerText()
  const lookup = useContext(RefsContext)!
  const w = useWritten(drawn)
  const a = w.shown
  const asked = useAsked(m, a, w)
  const form = formOf(a.form)
  return (
    <Page
      {...frame} icon="terminal" kind={t('kind.approval')} title={form ? t('form', { agent: visible(agentName(a.agent, lookup)), count: form.questions.length }) : <AskTitle a={a} />}
      input={{ beside: useBy(a.agent, m.created_at), body: <div className="flex flex-col gap-1"><Asks {...asked} /></div> }}
      output={{ yours: a.state !== 'settled' && !asked.answering, body: <div className="flex flex-col gap-1"><Reply {...asked} /></div> }}
    />
  )
}

/** It belongs to its proposal alone: once that waits no more, whatever became of it, there is its message and no button. */
function Rules({ m, audience, frame }: { m: Carded; audience: 'everyone' | 'leads' | 'manager'; frame: Frame }) {
  const { t } = useAnswerText()
  const { t: say } = useAttentionText()
  const { open } = useContext(RulesContext)
  const live = useLive(`rules:${m.project}`, ['projects'], () => calls.rules(m.project))
  const text = live.data?.items.find(r => r.suggestion?.id === m.record.id)
  const act = useAct()
  // Answered here, until that is read.
  const [answered, setAnswered] = useState(false)
  const answer = async (accept: boolean) => {
    if (await act.run(() => calls.answerRules(m.record.id, accept))) setAnswered(true)
  }
  return (
    <Page
      {...frame} icon="pen" kind={t('kind.rules')} title={say(`rules.${audience}`)}
      input={{
        beside: useBy(m.author.kind === 'agent' ? m.author.agent : '', m.created_at),
        body: <Keeps><MessageText m={m} />{text && <div className="mt-2"><Changes from={text.text} to={text.suggestion!.text} /></div>}{live.error !== undefined && <FailedRead error={live.error} retry={live.retry} />}</Keeps>,
      }}
      output={{
        yours: (live.data === undefined || text !== undefined) && !answered,
        body: text ? <><SuggestionButtons answer={answer} off={answered} busy={act.busy} onEdit={() => open(m.project, audience)} />{act.error !== null && <RefusalLine error={act.error} />}</>
          : live.data && <p className="text-xs text-ink-2" data-over="">{say('settled')}</p>,
      }}
    />
  )
}

function Report({ m, frame }: { m: Message; frame: Frame }) {
  const { t } = useAnswerText()
  const { t: say } = useChatText()
  const notice = useNotice()
  const foundMerged = useFoundMerged()
  const { merged, notice: noted, failed: lost } = m.record ?? {}
  const { channel, root } = m.place
  const { seen, failed } = useSeen(useMemo(() => ({ channel: channel.kind, id: channel.id, root: root ?? undefined }), [channel.kind, channel.id, root]))
  const title = merged ? visible(foundMerged(merged)) : lost ? <>{say(`card.failed.${lost.said.kind}`)} <AgentName id={lost.said.agent} /></> : <Refs text={noted ? notice(noted) : headingText(m.text)} />
  return (
    <Page {...frame} icon="talk" kind={t('kind.message')} title={<span lang={contentLang(m.text)}>{title}</span>}>
      <Block name={t('kind.message')}>
        <div className="-mx-4 -mb-2">
          <SeenContext.Provider value={seen}>
            {failed}
            <ListedRow m={m} at={false} />
          </SeenContext.Provider>
        </div>
        <Next className="pt-3" />
      </Block>
    </Page>
  )
}
