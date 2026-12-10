// A request's card (page.md 8.3 to 8.5, W27): an approval (a command, a file, permissions, a
// tool's use), a model's question, a denial by the automatic review. Open while its request is
// pending, one line once it is settled (inputs.md 2.3: the card is open or closed by its
// request's own state). Every answer written is listed with its state line; while one of them
// waits or is in progress the controls are hidden. The write names the request the card shows.
import { useRef, useState, type ReactNode } from 'react'
import { visible } from '@/content/visible'
import { cn } from '@/lib/utils'
import { Button } from '@/ui/primitives/button'
import { Diff } from '../../agents/output/Diff'
import { useAct } from '../../api/act'
import { notRead } from '../../api/client'
import * as calls from '../../api/calls'
import type { Approval, ApprovalAnswer, ApprovalKind, Form, Option, RequestWhole } from '../../api/types'
import { useLive, type LiveRead } from '../../api/useLive'
import { FailedRead, isNotHere, Placeholder, RefusalLine } from '../../app/frames'
import { TONE } from '../../app/roles'
import { SaidLine } from '../StateLine'
import { useChatText } from '../text'
import type { Carded } from './Card'
import { AgentName } from './Records'
import { QuestionForm } from './Question'
import { useWritten, type Written } from './written'

export function ApprovalCard({ m, a: drawn }: { m: Carded; a: Approval }) {
  const w = useWritten(drawn)
  const a = w.shown
  if (a.state === 'settled') return <Settled a={a} />
  return <Pending m={m} a={a} w={w} />
}

/** The page's words for an option: workriver's id, or the harness's own label of an `other:<n>`. */
function useOptionWords() {
  const { t } = useChatText()
  return (o: Option) => (o.id.startsWith('other:') ? visible(o.label ?? o.id) : t(`ask.option.${o.id as Exclude<Option['id'], `other:${number}`>}`))
}

/** What an answer gave: its option's words, or each question's answers. */
function useGiven(a: Approval) {
  const words = useOptionWords()
  return (x: ApprovalAnswer) => {
    if (x.option !== undefined) return words(a.options!.find(o => o.id === x.option)!)
    return a.form!.questions.map(q => `${visible(q.header ?? q.text)}: ${(x.answer![q.id] ?? []).map(visible).join(', ')}`).join('; ')
  }
}

/** Settled: one line (8.3: answered; withdrawn by the harness; gone with its start; 8.5: a denial not approved in time). */
function Settled({ a }: { a: Approval }) {
  const { t } = useChatText()
  const given = useGiven(a)
  const took = a.answers.find(x => x.delivery.state === 'effect')
  const line =
    a.settled_how === 'answered'
      ? took
        ? t('ask.answered', { given: given(took) })
        : t('ask.answeredBare')
      : a.settled_how === 'withdrawn'
        ? a.kind === 'denied' && a.answers.length === 0
          ? t('ask.expired')
          : t('ask.withdrawn')
        : t('ask.gone')
  return (
    <p className="text-xs text-ink-2" data-settled={a.settled_how}>
      {line}
    </p>
  )
}

const OPEN: ApprovalAnswer['delivery']['state'][] = ['waiting', 'begun']

function Pending({ m, a, w }: { m: Carded; a: Approval; w: Written<Approval> }) {
  const { t, when } = useChatText()
  const [whole, setWhole] = useState(false)
  const kind: ApprovalKind = a.kind
  // R11 is read once for the card: a file's change, an amendment's payload, and the whole
  // request when asked for (14.3: never polled). Read again on an output notice only while a
  // file's change is not recorded yet (8.3), which that notice may bring; once it is, the
  // request and its change are what they are, and a notice reads nothing.
  const amends = a.options?.some(o => o.id.startsWith('amend_')) === true
  const recorded = useRef<RequestWhole | null>(null)
  const request = useLive(kind === 'file' || amends || whole ? `request:${a.id}` : null, kind === 'file' ? ['output'] : [], async () => {
    if (recorded.current?.request.approval === a.id) return recorded.current
    const r = await calls.approvalRequest(a.id)
    if (kind === 'file' && r.item !== null) recorded.current = r
    return r
  })
  const answering = a.answers.some(x => OPEN.includes(x.delivery.state))
  return (
    <>
      <div className="flex min-w-0 flex-wrap items-baseline gap-x-1.5 text-xs text-ink-2" data-ask={kind}>
        {kind === 'denied' ? <span>{t('ask.head.denied')}</span> : null}
        <AgentName id={a.agent} />
        {kind !== 'denied' && <span>{t(`ask.head.${kind}`)}</span>}
        <span>· {when(Date.parse(m.created_at))}</span>
        <span className={TONE.you}>· {t('head.states.waiting')}</span>
      </div>
      <Body a={a} kind={kind} request={request} />
      {a.why !== null && kind !== 'denied' && <p className="text-xs whitespace-pre-wrap text-ink-2">{t('ask.why', { why: visible(a.why) })}</p>}
      {kind === 'question' && <p className="text-xs text-ink-2">{t('ask.stored')}</p>}
      <button type="button" className="self-start text-xs text-ink-2 underline underline-offset-2" aria-expanded={whole} onClick={() => setWhole(!whole)}>
        {t('ask.whole')}
      </button>
      {whole && <Whole read={request} />}
      {a.answers.length > 0 && <Answers m={m} a={a} />}
      {!answering && <Controls a={a} w={w} />}
      {!answering && amends && <Amendments a={a} read={request} />}
    </>
  )
}

function Body({ a, kind, request }: { a: Approval; kind: ApprovalKind; request: LiveRead<RequestWhole> }) {
  const { t } = useChatText()
  switch (kind) {
    case 'command':
    case 'tool':
      return (
        <>
          <Code text={a.summary} />
          <Where a={a} />
        </>
      )
    case 'file':
      return (
        <>
          <p className="text-sm">{visible(a.summary)}</p>
          <Change read={request} />
        </>
      )
    case 'permissions':
      return (
        <>
          <p className="text-sm">{visible(a.summary)}</p>
          <Where a={a} />
        </>
      )
    case 'question':
      return null
    case 'denied':
      return (
        <>
          <Code text={a.summary} />
          <Where a={a} />
          <p className="text-xs whitespace-pre-wrap text-ink-2">{a.why === null ? t('ask.noReason') : t('ask.rationale', { why: visible(a.why) })}</p>
          <p className="text-xs text-ink-2">{t('ask.retryLead')}</p>
        </>
      )
  }
}

/** Where it runs, when its harness said it (sidecar.md 4.3's `cwd`); nothing when it did not. */
function Where({ a }: { a: Approval }) {
  const { t } = useChatText()
  if (a.cwd === null) return null
  return (
    <p className="text-xs text-ink-2" data-cwd="">
      {t('ask.cwd')} <span className="font-mono text-ink">{visible(a.cwd)}</span>
    </p>
  )
}

function Code({ text }: { text: string }) {
  return <pre className="overflow-x-auto rounded-sm border border-line px-2 py-1 font-mono text-xs whitespace-pre-wrap">{visible(text)}</pre>
}

/** A file request's change: its item's tool row (R11, R13), never guessed; none yet until it is recorded. */
function Change({ read }: { read: LiveRead<RequestWhole> }) {
  const { t } = useChatText()
  if (read.error !== undefined && read.data === undefined) return isNotHere(read.error) ? <p className="text-xs text-ink-2">{t('ask.notArrived')}</p> : <FailedRead error={read.error} retry={read.retry} />
  if (read.data === undefined) return <Placeholder rows={2} />
  const item = read.data.item
  if (item === undefined) return null
  if (item === null) return <p className="text-xs text-ink-2" data-change="not_recorded">{t('ask.notRecorded')}</p>
  const diff = item.body.diff
  return <div data-change="">{typeof diff === 'string' ? <Diff text={diff} /> : <p className="text-xs text-ink-2">{t('ask.noDiff')}</p>}</div>
}

/** The whole request as its agent's file holds it (R11), as text. */
function Whole({ read }: { read: LiveRead<RequestWhole> }) {
  const { t } = useChatText()
  if (read.error !== undefined && read.data === undefined) return isNotHere(read.error) ? <p className="text-xs text-ink-2">{t('ask.notArrived')}</p> : <FailedRead error={read.error} retry={read.retry} />
  if (read.data === undefined) return <Placeholder rows={2} />
  return <Code text={JSON.stringify(read.data.request.body, null, 2)} />
}

/** An amendment's payload, as the harness offered it (R11's request row), under the options. */
function Amendments({ a, read }: { a: Approval; read: LiveRead<RequestWhole> }) {
  const words = useOptionWords()
  if (read.data === undefined) return null
  const offered = read.data.request.body.options as { id: string; payload: unknown }[]
  return (
    <dl className="flex flex-col gap-1 text-xs" data-amendments="">
      {a.options!
        .filter(o => o.id.startsWith('amend_'))
        .map(o => (
          <div key={o.id}>
            <dt className="text-ink-2">{words(o)}</dt>
            <dd>
              <Code text={JSON.stringify(offered.find(x => x.id === o.id)!.payload, null, 2)} />
            </dd>
          </div>
        ))}
    </dl>
  )
}

/** Every answer written, oldest first, each with what it gave and its state line. */
function Answers({ m, a }: { m: Carded; a: Approval }) {
  const given = useGiven(a)
  return (
    <ol className="flex flex-col gap-0.5" data-answers="">
      {a.answers.map(x => (
        <li key={x.id} className="text-xs" data-answer={x.delivery.state}>
          <span className="text-ink">{given(x)}</span>
          {x.said && <SaidLine m={m} s={x.said} quiet={false} />}
        </li>
      ))}
    </ol>
  )
}

/** The options the harness offered, in its order, or the question's form. */
function Controls({ a, w }: { a: Approval; w: Written<Approval> }) {
  const act = useAct()
  const words = useOptionWords()
  const off = act.busy || w.wrote
  const send = (p: calls.Pick) =>
    void act.run(() => calls.answerApproval(a.id, p)).then(r => {
      if (r !== null) w.took(notRead(r.value) ? null : r.value.approval)
    })
  let controls: ReactNode
  if (a.form) controls = <QuestionForm form={a.form as Form} busy={off} send={answer => send({ answer })} />
  else
    controls = (
      <div className="flex flex-wrap gap-1.5" data-options="">
        {a.options!.map((o, k) => (
          <Button key={o.id} size="sm" variant={k === 0 ? 'default' : 'outline'} disabled={off} className={cn(o.id.startsWith('other:') && 'font-mono')} onClick={() => send({ option: o.id })}>
            {words(o)}
          </Button>
        ))}
      </div>
    )
  return (
    <div className="flex flex-col gap-1.5">
      {controls}
      {act.error !== null && <RefusalLine error={act.error} />}
    </div>
  )
}
