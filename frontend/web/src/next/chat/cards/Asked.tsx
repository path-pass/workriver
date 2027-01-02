// What an agent asks and does not wait for (page.md 8.4, sidecar.md 5.5): its questions, answered
// here by a message of the user's to that agent, in the card's own thread (a card in a thread: in
// that thread). The answer goes the way of every message the user sends (outbox.ts), under the
// card's id as its draft, so a card has one; another word on it is written in the box. Answered,
// the card is the answer with its state line, the choices on asking. What was being written here
// and is not that answer stays under it, to copy or discard; an answer not sent yet or refused
// says so on the card whatever became of it.
import { useContext, useEffect } from 'react'
import { visible } from '@/content/visible'
import type { Message } from '../../api/messages'
import type { Question } from '../../api/harness'
import type * as wire from '../../api/wire'
import { Left } from '../../intents/detail/late'
import { clean, written } from '../compose'
import { NotSent, MessageText } from '../Message'
import { CardDraftsContext, useOpened, useOpenedIn } from '../opened'
import { drawn, useOutboxes, usePending } from '../outbox'
import { RefsContext } from '../refs'
import { StateLine } from '../StateLine'
import { useChatText } from '../text'
import type { Carded } from './Card'
import { answerOf, NOTHING, QuestionForm, useCardDraft } from './Question'

const MINUTE = 60_000

export function QuestionCard({ m, q }: { m: Carded; q: wire.QuestionCard }) {
  const { t, when } = useChatText()
  const asked = Date.parse(q.at)
  const mine = useMine(m)
  const { outbox, sent } = mine
  return (
    <>
      {/* Its output came late: the card stands where it came, and says when it was asked. */}
      {Date.parse(m.created_at) - asked >= MINUTE && <p className="text-xs text-ink-2" data-asked-at="">{t('ask.askedAt', { time: when(asked) })}</p>}
      {q.answer === undefined ? <Open m={m} q={q} mine={mine} /> : <Answered m={m} q={q} mine={mine} answer={q.answer} />}
      {(sent?.state === 'held' || sent?.state === 'refused') && <NotSent p={sent} outbox={outbox} />}
    </>
  )
}

/** Of the card `m`: the outbox its answer goes through, that answer while it is there, and the last that was written from here: what was given, by its message. */
function useMine(m: Message) {
  const { channel, root } = m.place
  const at = { project: m.project, intent: channel.kind === 'intent' ? channel.id : undefined, root: root ?? m.id }
  const outbox = useOutboxes().of(at)
  const [receipt, setReceipt] = useOpenedIn<{ id: string; given: unknown } | null>(useContext(CardDraftsContext), m.id, 'receipt', null)
  return { at, outbox, sent: usePending(outbox).find(p => p.draft === m.id), receipt, setReceipt }
}
type Mine = ReturnType<typeof useMine>

function Open({ m, q, mine }: { m: Carded; q: wire.QuestionCard; mine: Mine }) {
  const { t } = useChatText()
  const { agents } = useContext(RefsContext)!
  const [drafted] = useCardDraft(m.id)
  const agent = m.record.id
  const { at, outbox, sent, setReceipt } = mine
  // Of those read, one that is not there is closed: a closed manager is in no list (agents.ts).
  if (agents !== undefined && (agents.get(agent)?.state ?? 'closed') === 'closed') {
    return (
      <>
        <Choices m={m} q={q} />
        <p className="text-xs text-ink-2">{t('agent.closed')}</p>
        <Unsent m={m} q={q} mine={mine} />
      </>
    )
  }
  const send = (given: Record<string, string[]>) => {
    const text = messageOf(q, k => given[k]!)
    const recipient = `agent:${agent}` as const
    const { channel } = m.place
    outbox.add({
      draft: m.id,
      byReceipt: id => setReceipt({ id, given: drafted }),
      message: drawn(at, text, recipient, m.id),
      post: async () => ({ to: { channel: channel.kind, id: channel.id, root: at.root }, recipient, text, draft: m.id, files: [] }),
    })
  }
  // Not before its agent is read: a closed one would never get the card's one answer.
  return <QuestionForm id={m.id} form={{ questions: questionsOf(m, q) }} busy={sent !== undefined} send={agents && send} beside={t('ask.goesOn')} />
}

function Answered({ m, q, mine, answer }: { m: Carded; q: wire.QuestionCard; mine: Mine; answer: Message }) {
  const { t, when } = useChatText()
  const [open, setOpen] = useOpened(m.id, 'choices', false)
  const { outbox, sent } = mine
  // Sent from a card, its thread may not be open to see it written.
  useEffect(() => outbox.written([answer]), [outbox, sent, answer])
  return (
    <>
      <div className="flex flex-wrap items-baseline gap-x-3 text-xs text-ink-2">
        <span data-answered="">{[t('ask.answeredBare'), t('you'), when(Date.parse(answer.created_at))].join(' · ')}</span>
        <button type="button" className="underline underline-offset-2 hover:text-ink" aria-expanded={open} onClick={() => setOpen(!open)}>
          {t('ask.choices')}
        </button>
      </div>
      {open && <Choices m={m} q={q} />}
      {/* What was sent is stored without the signs that hide. */}
      <MessageText m={answer} said={headed(m, 0) ? clean(quote(q.questions[0]!)) : undefined} />
      <StateLine m={answer} />
      <Unsent m={m} q={q} mine={mine} answer={answer} />
    </>
  )
}

/** What is written in the card's form, now that the form is gone: nothing while it is on its way, nor where the answer that stands is just that. */
function Unsent({ m, q, mine, answer }: { m: Message; q: wire.QuestionCard; mine: Mine; answer?: Message }) {
  const [drafted, setDrafted] = useCardDraft(m.id)
  const { outbox, sent, receipt } = mine
  const given = questionsOf(m, q).map(x => answerOf(drafted, x))
  const some = q.questions.flatMap((x, k) => (given[k]!.length > 0 ? [{ x, words: given[k]!.join(', ') }] : []))
  if (some.length === 0 || sent?.state === 'sending' || sent?.state === 'sent') return null
  // Of a long answer only the beginning is here: it is this one by its receipt, if nothing was changed since.
  if (answer && (answer.long ? receipt?.id === answer.id && receipt.given === drafted : clean(messageOf(q, k => given[k]!)) === answer.text)) return null
  const text = q.questions.length === 1 ? some[0]!.words : some.map(s => quote(s.x) + s.words).join('\n\n')
  return (
    <div className="flex flex-col gap-1 rounded-sm border border-line px-2 py-1" data-left="">
      <p className="text-sm wrap-anywhere whitespace-pre-wrap">{visible(text)}</p>
      <Left
        text={text}
        discard={() => {
          setDrafted(NOTHING)
          outbox.remove(m.id)
        }}
      />
    </div>
  )
}

/** Its questions as a form's: a choice that shows nothing would answer nothing. */
const questionsOf = (m: Message, q: wire.QuestionCard): Question[] =>
  q.questions.map((x, k) => ({ id: String(k), text: headed(m, k) ? '' : x.title, options: x.options?.filter(written).map(label => ({ label })), multi: false, other: true }))

/** The message that answers it: each question over what is given to it. */
const messageOf = (q: wire.QuestionCard, given: (k: number) => string[]) => q.questions.map((x, k) => quote(x) + given(k).join(', ')).join('\n\n')

/** A question over its answer, in the message that is sent. */
const quote = (x: wire.QuestionCard['questions'][number]) => `> ${x.title.replaceAll('\n', '\n> ')}\n\n`

/** Its first question is the message's heading (Message.tsx), and not said again. */
const headed = (m: Message, k: number) => k === 0 && m.place.root === null

/** What was asked, to read only. */
function Choices({ m, q }: { m: Message; q: wire.QuestionCard }) {
  return q.questions.map((x, k) => (
    <div key={k} className="text-sm wrap-anywhere" data-question={k}>
      {!headed(m, k) && <p className="whitespace-pre-wrap">{visible(x.title)}</p>}
      {x.options && (
        <ul className="list-disc pl-5">
          {x.options.map((o, i) => <li key={i}>{visible(o)}</li>)}
        </ul>
      )}
    </div>
  ))
}
