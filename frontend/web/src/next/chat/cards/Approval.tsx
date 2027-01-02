// A request's card (page.md 8.3 to 8.5, W27): an approval (a command, a file, permissions, a
// tool's use), a model's question, a denial by the automatic review. Open while its request is
// pending, two short lines once it is settled (inputs.md 2.3: the card is open or closed by its
// request's own state). Every answer written is listed with its state line; while one of them
// waits or is in progress the controls are hidden. The write names the request the card shows.
// An option that accepts waits until the card shows what accepting does, whole (shownWhole);
// one that refuses or cancels never waits.
import { useState, type ReactNode } from 'react'
import { visible, visibleStrict } from '@/content/visible'
import { Button } from '@/ui/primitives/button'
import { Diff } from '../../agents/output/Diff'
import { LARGE } from '../../agents/output/text'
import { useAct } from '../../api/act'
import { notRead, Refused } from '../../api/client'
import * as calls from '../../api/calls'
import type { AnswerIn, Answered, Approval, Choice, RequestWhole } from '../../api/wire'
import { approvalKind, fieldsOf, formAnswerOf, formOf, type ApprovalKind, type OptionId } from '../../api/harness'
import { useLive, type LiveRead } from '../../api/useLive'
import { FailedRead, Placeholder, RefusalLine } from '../../app/frames'
import { TONE } from '../../app/roles'
import { SaidLine } from '../StateLine'
import { useOpened } from '../opened'
import { useChatText } from '../text'
import type { Carded } from './Card'
import { AgentName } from './Records'
import { Marked, MarkNote, Original, type OriginalOf } from './Marked'
import { QuestionForm } from './Question'
import { useWritten, type Written } from './written'

export function ApprovalCard({ m, a: drawn }: { m: Carded; a: Approval }) {
  const w = useWritten(drawn)
  const a = w.shown
  if (a.state === 'settled') return <Settled a={a} />
  return <Pending key={a.id} m={m} a={a} w={w} />
}

/** The page's words for an option: those of an id it has words for, else the harness's own label, else the id. */
function useOptionWords() {
  const { t } = useChatText()
  return (o: Choice) => (known(o) ? t(`ask.option.${o.id as OptionId}`) : visible(o.label ?? o.id))
}

/** What an answer gave: its option's words, or each question's answers. */
function useGiven(a: Approval) {
  const words = useOptionWords()
  return (x: Answered) => {
    if (x.option !== undefined) {
      const o = (a.options ?? []).find(c => c.id === x.option)
      return o ? words(o) : visible(x.option)
    }
    // A form's answer as each question's texts; one of another shape, or of a form the page
    // cannot read, as the JSON it is.
    const form = formOf(a.form)
    const given = formAnswerOf(x.answer)
    if (form === null || given === null) return visibleStrict(JSON.stringify(x.answer) ?? '')
    return form.questions.map(q => `${visible(q.header ?? q.text)}: ${(given[q.id] ?? []).map(visible).join(', ')}`).join('; ')
  }
}

/** How a settled one ended, in one line (8.3: answered; withdrawn by the harness; gone with its start; 8.5: a denial not approved in time). */
function Ended({ a }: { a: Approval }) {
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

/** Settled: who asked what, cut to one line, and how it ended. */
function Settled({ a }: { a: Approval }) {
  return (
    <>
      <div className="flex min-w-0 items-baseline gap-x-1.5 text-xs whitespace-nowrap text-ink-2" data-asked={a.kind}>
        <AgentName id={a.agent} />
        {approvalKind(a.kind) !== 'denied' && <AskHead kind={a.kind} />}
        <span className="min-w-0 truncate font-mono" title={visibleStrict(a.summary)}>{visibleStrict(a.summary)}</span>
      </div>
      <Ended a={a} />
    </>
  )
}

const OPEN: Answered['delivery']['state'][] = ['waiting', 'begun']

/**
 * The option ids the page understands: what answering by each does (sidecar.md 5.5). Any other
 * (an id the page does not know yet, a harness's `other:<n>`) is drawn with its terms and is
 * enabled and can be chosen (the user, 2026-12-13, page.md 8.3).
 */
const UNDERSTOOD: Record<OptionId, true> = { accept: true, accept_session: true, decline: true, cancel: true, amend_exec_policy: true, amend_network_allow: true, amend_network_deny: true, grant_turn: true, grant_session: true, deny: true, approve_retry: true }
const KNOWN: ReadonlySet<string> = new Set(Object.keys(UNDERSTOOD))
const known = (o: Choice) => KNOWN.has(o.id)
/** An option whose effect is its own payload (an amendment, a grant, one the page does not understand): drawn with it (R11). */
const withTerms = (o: Choice) => o.id.startsWith('amend_') || o.id.startsWith('grant_') || !known(o)
/** The options that refuse or cancel. */
const REFUSING: Choice['id'][] = ['decline', 'cancel', 'deny']

/** The payload the harness offered with option `id` (R11's request row), when the request names it. */
function termsOf(r: RequestWhole, id: string): { payload: unknown } | undefined {
  const offered = fieldsOf(r.request.body).options
  if (!Array.isArray(offered)) return undefined
  const o = offered.map(fieldsOf).find(x => x.id === id && 'payload' in x)
  return o && { payload: o.payload }
}

/** A Claude tool's use as its frame names it (R11's request row): the tool and its whole input; null when the frame does not. */
function toolOf(r: RequestWhole): { name: string; input: unknown } | null {
  const asked = (fieldsOf(r.request.body).native as { request?: { tool_name?: unknown; input?: unknown } } | undefined)?.request
  return typeof asked?.tool_name === 'string' && asked.input !== null && typeof asked.input === 'object' ? { name: asked.tool_name, input: asked.input } : null
}

/**
 * Whether everything that decides what accepting does is on the card, whole (page.md 8.3): the
 * terms of each option that has them; a file's change, drawn whole (a diff over the drawing bound
 * is folded); a Claude tool's name and whole input, which its allow sends. A command's line and
 * where it runs, a question and a denial are the card's own fields, always whole. Only then is an
 * option that accepts enabled; one that refuses or cancels always is.
 */
function shownWhole(a: Approval, read: LiveRead<RequestWhole>): boolean {
  const r = read.data
  if (a.options?.some(withTerms) && (r === undefined || a.options.some(o => withTerms(o) && termsOf(r, o.id) === undefined))) return false
  switch (a.kind) {
    case 'file': {
      const diff = fieldsOf(r?.item?.body).diff
      return typeof diff === 'string' && diff.length <= LARGE
    }
    case 'tool':
      return r !== undefined && toolOf(r) !== null
    case 'command':
    case 'permissions':
    case 'question':
    case 'denied':
      return true
    default:
      // A kind the page has no drawing of: drawn as it came, it is whole once the request is read.
      return r !== undefined
  }
}

const notArrived = (e: unknown) => e instanceof Refused && e.status === 404 && e.refusal.code === 'inputs.request_not_here'

/** The request belongs to this card. Close its live read as soon as the
 * material is complete. An unrelated refusal waits for an explicit retry. */
function useRequest(id: string, needed: boolean): LiveRead<RequestWhole> {
  const [done, setDone] = useState<RequestWhole | Refused>()
  const read = useLive(needed && !done ? `request:${id}` : null, ['output'], async life => {
    try {
      const r = await calls.approvalRequest(id)
      if (!life.ended && r.item !== null) setDone(r)
      return r
    } catch (e) {
      if (!life.ended && e instanceof Refused && !notArrived(e)) setDone(e)
      throw e
    }
  })
  if (!needed) return read
  if (done instanceof Refused) return { data: undefined, error: done, retry: () => setDone(undefined) }
  return done ? { ...read, data: done } : read
}

/** The request `a` of the card `m`, with what is read of it: for what it asks (`Asks`) and for what is answered (`Reply`). */
export function useAsked(m: Carded, a: Approval, w: Written<Approval>) {
  // The whole request shown, kept by the message's id outside the row (opened.ts).
  const [open, setOpen] = useOpened(m.id, 'request', false)
  const kind = approvalKind(a.kind)
  const terms = a.options?.some(withTerms) === true
  const request = useRequest(a.id, kind === 'file' || kind === 'tool' || kind === null || terms || open)
  const answering = a.answers.some(x => OPEN.includes(x.delivery.state))
  const details = a.state !== 'settled' && !answering && terms && request.data ? optionTerms(a, request.data) : []
  return { m, a, w, kind, open, setOpen, request, answering, whole: shownWhole(a, request), details }
}
type Asked = ReturnType<typeof useAsked>

function Pending({ m, a, w }: { m: Carded; a: Approval; w: Written<Approval> }) {
  const { t, when } = useChatText()
  const asked = useAsked(m, a, w)
  return (
    <>
      <div className="flex min-w-0 flex-wrap items-baseline gap-x-1.5 text-xs text-ink-2" data-ask={a.kind}>
        <AskTitle a={a} />
        <span>· {when(Date.parse(m.created_at))}</span>
        {/* An answer on its way: nothing is left for the user to do. */}
        {!asked.answering && <span className={TONE.you}>· {t('head.states.waiting')}</span>}
      </div>
      <Asks {...asked} />
      <Reply {...asked} />
    </>
  )
}

/** Who asks what, by its kind. */
export function AskTitle({ a }: { a: Approval }) {
  const { t } = useChatText()
  return approvalKind(a.kind) === 'denied' ? <><span>{t('ask.head.denied')}</span> <AgentName id={a.agent} /></> : <><AgentName id={a.agent} /> <AskHead kind={a.kind} /></>
}

/** What it asks, and why. */
export function Asks({ a, kind, open, setOpen, request, details }: Asked) {
  const { t } = useChatText()
  const summary = kind === 'command' || kind === 'denied' || kind === 'tool' || kind === 'permissions'
  return (
    <>
      <Body a={a} kind={kind} request={request} />
      <MarkNote texts={[a.cwd ?? '', summary ? a.summary : '', ...details.map(d => d.text)]} />
      {a.why !== null && kind !== 'denied' && <p className="text-xs whitespace-pre-wrap text-ink-2">{t('ask.why', { why: visible(a.why) })}</p>}
      {kind === 'question' && <p className="text-xs text-ink-2">{t('ask.stored')}</p>}
      {kind !== null && (
        <button type="button" className="self-start text-xs text-ink-2 underline underline-offset-2" aria-expanded={open} onClick={() => setOpen(!open)}>
          {t('ask.whole')}
        </button>
      )}
      {kind !== null && open && <Whole read={request} />}
      {request.error !== undefined && (notArrived(request.error)
        ? <p className="text-xs text-ink-2">{t('ask.notArrived')}</p>
        : <FailedRead error={request.error} retry={request.retry} />)}
    </>
  )
}

/** The answers written, and the buttons or the form while none of them is on its way; of a settled one, how it ended. */
export function Reply({ m, a, w, request, answering, whole, details }: Asked) {
  const { t } = useChatText()
  const waits = a.state !== 'settled' && !answering
  return (
    <>
      {a.state === 'settled' && <Ended a={a} />}
      {a.answers.length > 0 && <Answers m={m} a={a} />}
      {waits && <Controls id={m.id} a={a} w={w} whole={whole} />}
      {waits && !whole && request.data !== undefined && <p className="text-xs text-ink-2" data-not-whole="">{t('ask.notWhole')}</p>}
      {details.length > 0 && <Terms details={details} />}
    </>
  )
}

function Body({ a, kind, request }: { a: Approval; kind: ApprovalKind | null; request: LiveRead<RequestWhole> }) {
  const { t } = useChatText()
  switch (kind) {
    case 'command':
    case 'permissions':
      return (
        <>
          <Code text={a.summary} mark={kind} />
          <Where a={a} />
        </>
      )
    case 'tool':
      return (
        <>
          <Code text={a.summary} mark="tool" />
          <Where a={a} />
          <Tool read={request} />
        </>
      )
    case 'file':
      return (
        <>
          <p className="text-sm">{visible(a.summary)}</p>
          <Change read={request} />
        </>
      )
    case 'question':
      return null
    case 'denied':
      return (
        <>
          <Code text={a.summary} mark="command" />
          <Where a={a} />
          <p className="text-xs whitespace-pre-wrap text-ink-2">{a.why === null ? t('ask.noReason') : t('ask.rationale', { why: visible(a.why) })}</p>
          <p className="text-xs text-ink-2">{t('ask.retryLead')}</p>
        </>
      )
    case null:
      // A kind the page has no drawing of (wire.md 3): its head is its kind; the request, whole as it came.
      return (
        <>
          <Code text={a.summary} />
          <Where a={a} />
          <Whole read={request} />
        </>
      )
  }
}

/** What a request asks, by its kind (`ask.head`); a kind the page has no words for, as itself (wire.md 3). */
export function AskHead({ kind }: { kind: string }) {
  const { t } = useChatText()
  const known = approvalKind(kind)
  return known === null ? <span data-unknown-kind="">{visible(kind)}</span> : <span>{t(`ask.head.${known}`)}</span>
}

/** Where it runs, when its harness said it (sidecar.md 4.3's `cwd`); nothing when it did not. */
function Where({ a }: { a: Approval }) {
  const { t } = useChatText()
  if (a.cwd === null) return null
  return (
    <p className="text-xs text-ink-2" data-cwd="">
      {t('ask.cwd')} <span className="font-mono wrap-anywhere text-ink"><Marked text={a.cwd} /></span>
      <Original text={a.cwd} what="folder" />
    </p>
  )
}

function Code({ text, mark }: { text: string; mark?: OriginalOf }) {
  return (
    <>
      <pre className="rounded-sm border border-line px-2 py-1 font-mono text-xs whitespace-pre-wrap wrap-anywhere">{mark ? <Marked text={text} /> : visibleStrict(text)}</pre>
      {mark && <Original text={text} what={mark} />}
    </>
  )
}

const paths = {
  draw: (path: string) => <><Marked text={path} /><Original text={path} what="path" /></>,
  note: (names: string[]) => <MarkNote texts={names} />,
}

/** A file request's change: its item's tool row (R11, R13), never guessed; none yet until it is recorded. */
function Change({ read }: { read: LiveRead<RequestWhole> }) {
  const { t } = useChatText()
  if (read.error !== undefined) return null
  if (read.data === undefined) return <Placeholder rows={2} />
  const item = read.data.item
  if (item === undefined) return null
  if (item === null) return <p className="text-xs text-ink-2" data-change="not_recorded">{t('ask.notRecorded')}</p>
  const diff = fieldsOf(item.body).diff
  return <div data-change="">{typeof diff === 'string' ? <Diff text={diff} paths={paths} /> : <p className="text-xs text-ink-2">{t('ask.noDiff')}</p>}</div>
}

/** The whole request as the data service holds it (R11), as text. */
function Whole({ read }: { read: LiveRead<RequestWhole> }) {
  if (read.error !== undefined) return null
  if (read.data === undefined) return <Placeholder rows={2} />
  return <Code text={JSON.stringify(read.data.request.body, null, 2)} />
}

/** A Claude tool's name and its whole input (R11), open: what its allow sends. */
function Tool({ read }: { read: LiveRead<RequestWhole> }) {
  const { t } = useChatText()
  if (read.error !== undefined) return null
  if (read.data === undefined) return <Placeholder rows={2} />
  const tool = toolOf(read.data)
  if (tool === null) return null
  return (
    <div className="flex flex-col gap-1 text-xs" data-tool="">
      <p className="text-ink-2">{t('ask.toolInput', { tool: visible(tool.name) })}</p>
      <Code text={JSON.stringify(tool.input, null, 2)} />
    </div>
  )
}

/** The terms of each option that has them, as the harness offered them (R11's request row), under the options. */
function optionTerms(a: Approval, r: RequestWhole) {
  return (a.options ?? []).filter(withTerms).flatMap(option => {
    const terms = termsOf(r, option.id)
    if (!terms) return []
    return [{ option, text: JSON.stringify(terms.payload, null, 2) ?? String(terms.payload) }]
  })
}

function Terms({ details }: { details: ReturnType<typeof optionTerms> }) {
  const words = useOptionWords()
  return (
    <dl className="flex flex-col gap-1 text-xs" data-terms="">
      {details.map(({ option, text }) => (
        <div key={option.id}>
          <dt className="text-ink-2">{words(option)}</dt>
          <dd>
            <Code text={text} mark={{ terms: words(option) }} />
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

/**
 * The options the harness offered, in its order, or the question's form; a form of a shape the
 * page cannot read is shown as the JSON it is, and cannot be filled in. One that accepts is
 * enabled only when the card is whole (shownWhole); one with terms is drawn with them, so not
 * before; one the page does not understand (KNOWN) is too, once its terms are on the card (the
 * user decided on 2026-12-13 that it is, page.md 8.3); one that refuses or cancels is always there.
 */
function Controls({ id, a, w, whole }: { id: string; a: Approval; w: Written<Approval>; whole: boolean }) {
  const act = useAct()
  const words = useOptionWords()
  const off = act.busy || w.wrote
  const send = (p: AnswerIn) =>
    void act.run(() => calls.answerApproval(a.id, p)).then(r => {
      if (r !== null) w.took(notRead(r.value) ? null : r.value.approval)
    })
  let controls: ReactNode
  const form = formOf(a.form)
  if (form) controls = <QuestionForm id={id} form={form} busy={off} send={answer => send({ answer })} />
  else if (a.form !== undefined && a.form !== null) controls = <Code text={JSON.stringify(a.form, null, 2) ?? String(a.form)} />
  else
    controls = (
      <div className="flex flex-wrap gap-1.5" data-options="">
        {(a.options ?? []).filter(o => whole || !withTerms(o)).map(o => (
          <Button
            key={o.id} data-option={o.id} type="button" size="sm" variant="outline"
            disabled={off || (!whole && !REFUSING.includes(o.id))}
            onKeyDown={e => { if (e.key === 'Enter') e.preventDefault() }}
            onClick={() => send({ option: o.id })}
          >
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
