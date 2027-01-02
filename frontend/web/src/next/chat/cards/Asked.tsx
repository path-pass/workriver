// What an agent asks and does not wait for (page.md 8.4, sidecar.md 5.5): its questions, answered
// here by a message of the user's to that agent, in the card's own thread (a card in a thread: in
// that thread). The answer goes the way of every message the user sends (outbox.ts), under the
// card's id and its opening as its draft, so an opening has one; another word on it is written in
// the box. Answered, the card is the answer with its state line, the choices on asking; settled or
// over, it says so and has no form. What was being written here and is not that answer stays under
// it, to copy or discard, and is in the form of the next opening; an answer not sent yet or
// refused says so on the card whatever became of it.
import { useContext, useEffect } from 'react'
import { visible } from '@/content/visible'
import type { Message } from '../../api/messages'
import type * as wire from '../../api/wire'
import { Left } from '../../intents/detail/late'
import { Prose } from '../../intents/detail/Prose'
import { Stays } from '../../lib/Stays'
import { clean, headingOf, written } from '../compose'
import { NotSent, MessageText } from '../Message'
import { CardDraftsContext, useOpened, useOpenedIn } from '../opened'
import { drawn, useOutboxes, usePending } from '../outbox'
import { RefsContext } from '../refs'
import { StateLine } from '../StateLine'
import { useCalled, useChatText } from '../text'
import type { Carded } from './Card'
import { answerOf, NOTHING, QuestionForm, useCardDraft, type Asked } from './Question'

const MINUTE = 60_000

export function QuestionCard({ m, q }: { m: Carded; q: wire.QuestionCard }) {
  const { t, when } = useChatText()
  const asked = Date.parse(q.at)
  return (
    <>
      {/* Its output came late: the card stands where it came, and says when it was asked. */}
      {Date.parse(m.created_at) - asked >= MINUTE && <p className="text-xs text-ink-2" data-asked-at="">{t('ask.askedAt', { time: when(asked) })}</p>}
      <Background m={m} q={q} />
      <QuestionReply m={m} q={q} />
    </>
  )
}

/** What is said under the one question of `--ask`, whose text is both. Codex's own lists what the form has. */
export function Background({ m, q }: { m: Carded; q: wire.QuestionCard }) {
  const title = `${q.questions[0]!.title}\n\n`
  return q.questions.length === 1 && m.text.startsWith(title) && <div className="my-1 border-l-2 border-line pl-2.5" data-background=""><MessageText m={m} said={title} /></div>
}

/** Its form, or what became of it. `titled`: its first question stands over this, whatever the card's own place. */
export function QuestionReply({ m, q, titled = false }: { m: Carded; q: wire.QuestionCard; titled?: boolean }) {
  const mine = useMine(m, q, titled)
  const { outbox, sent } = mine
  return (
    <>
      <Stays className="flex flex-col gap-1">{q.answer !== undefined ? <Answered m={m} q={q} mine={mine} answer={q.answer} /> : q.state === 'open' ? <Open m={m} q={q} mine={mine} /> : <Ended m={m} q={q} mine={mine} />}</Stays>
      {(sent?.state === 'held' || sent?.state === 'refused') && <NotSent p={sent} outbox={outbox} />}
    </>
  )
}

/** Of the card `m`: the outbox its answer goes through, the draft of this opening's (the service's `DraftId::opening`) and that answer while it is there, and the last that was written from here: what was given, by its message. `headed`: whether question `k` stands over the card (Message.tsx, or `titled`) and is not said again; with a later one there each keeps its own title. */
function useMine(m: Message, q: wire.QuestionCard, titled: boolean) {
  const { channel, root } = m.place
  const at = { project: m.project, intent: channel.kind === 'intent' ? channel.id : undefined, root: root ?? m.id }
  const outbox = useOutboxes().of(at)
  const draft = q.opening === 1 ? m.id : `${m.id}:${q.opening}`
  const [receipt, setReceipt] = useOpenedIn<{ id: string; given: unknown } | null>(useContext(CardDraftsContext), m.id, 'receipt', null)
  const headed = (k: number) => k === 0 && (titled || (root === null && headingOf(q.questions) === q.questions[0]))
  return { headed, at, outbox, draft, sent: usePending(outbox).find(p => p.draft === draft), receipt, setReceipt }
}
type Mine = ReturnType<typeof useMine>

function Open({ m, q, mine }: { m: Carded; q: wire.QuestionCard; mine: Mine }) {
  const { t } = useChatText()
  const [drafted] = useCardDraft(m.id)
  const { headed, at, outbox, draft, sent, setReceipt } = mine
  const send = (given: Record<string, string[]>) => {
    const text = messageOf(q, k => given[k]!)
    const recipient = `agent:${m.record.id}` as const
    const { channel } = m.place
    outbox.add({
      draft,
      byReceipt: id => setReceipt({ id, given: drafted }),
      message: drawn(at, text, recipient, draft),
      post: async () => ({ to: { channel: channel.kind, id: channel.id, root: at.root }, recipient, text, draft, files: [] }),
    })
  }
  const underWay = sent?.state === 'sending' || sent?.state === 'sent'
  return <QuestionForm id={m.id} form={{ questions: questionsOf(q, headed) }} busy={sent !== undefined} send={send} beside={underWay ? t('answerWaits') : undefined} />
}

/** Settled by its asker, or over: what was asked and how it ended, without a form. */
function Ended({ m, q, mine }: { m: Carded; q: wire.QuestionCard; mine: Mine }) {
  const { t } = useChatText()
  const called = useCalled()
  const { agents } = useContext(RefsContext)!
  const agent = agents?.get(m.record.id)
  // Of those read, one that is not there is closed: a closed manager is in no list (agents.ts).
  const closed = agents !== undefined && (agent?.state ?? 'closed') === 'closed'
  const how = q.state === 'settled' ? [t('ask.settled', { agent: agent ? called(agent.name, agent.role) : m.record.id.slice(0, 8) })] : [t('ask.over'), ...(closed ? [t('agent.closed')] : [])]
  return (
    <>
      <Choices q={q} headed={mine.headed} />
      <p className="text-xs text-ink-2" data-ended={q.state}>{how.join(' · ')}</p>
      <Unsent m={m} q={q} mine={mine} />
    </>
  )
}

function Answered({ m, q, mine, answer }: { m: Carded; q: wire.QuestionCard; mine: Mine; answer: Message }) {
  const { t, when } = useChatText()
  const [open, setOpen] = useOpened(m.id, 'choices', false)
  const { outbox, sent } = mine
  // Sent from a card, its thread may not be open to see it written.
  useEffect(() => outbox.written([answer]), [outbox, sent, answer])
  // What was sent is stored without the signs that hide.
  const title = clean(quote(q.questions[0]!))
  const said = mine.headed(0) ? title : undefined
  // A choice is drawn as the form drew it, not as Markdown, and then the words that go with it. Of a long answer only the beginning is here: one cut before the words says nothing of the rest.
  const alone = (o: string) => !answer.long && title + clean(o) === answer.text
  const withWords = (o: string) => answer.text.startsWith(`${title}${clean(o)}\n\n`)
  const choice = q.questions.length === 1 ? q.questions[0]!.options?.find(o => alone(o) || withWords(o)) : undefined
  return (
    <>
      <div className="flex flex-wrap items-baseline gap-x-3 text-xs text-ink-2">
        <span data-answered="">{[t('ask.answeredBare'), t('you'), when(Date.parse(answer.created_at))].join(' · ')}</span>
        <button type="button" className="underline underline-offset-2 hover:text-ink" aria-expanded={open} onClick={() => setOpen(!open)}>
          {t('ask.choices')}
        </button>
      </div>
      {open && <Choices q={q} headed={mine.headed} />}
      {choice === undefined ? <MessageText m={answer} said={said} /> : said === undefined && <div className="min-w-0 text-sm break-words" data-text=""><Prose text={title} fold={false} /></div>}
      {choice !== undefined && <p className="text-sm wrap-anywhere whitespace-pre-wrap" data-text="" data-choice="">{visible(choice)}</p>}
      {choice !== undefined && withWords(choice) && <MessageText m={answer} said={`${title}${clean(choice)}\n\n`} />}
      <StateLine m={answer} />
      <Unsent m={m} q={q} mine={mine} answer={answer} />
    </>
  )
}

/** What is written in the card's form, now that the form is gone: nothing while it is on its way, nor where the answer that stands is just that. */
function Unsent({ m, q, mine, answer }: { m: Message; q: wire.QuestionCard; mine: Mine; answer?: Message }) {
  const [drafted, setDrafted] = useCardDraft(m.id)
  const { headed, outbox, draft, sent, receipt } = mine
  const given = questionsOf(q, headed).map(x => answerOf(drafted, x))
  const some = q.questions.flatMap((x, k) => (given[k]!.length > 0 ? [{ x, words: given[k]!.join('\n\n') }] : []))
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
          outbox.remove(draft)
        }}
      />
    </div>
  )
}

/** Its questions as a form's: a choice that shows nothing would answer nothing. */
const questionsOf = (q: wire.QuestionCard, headed: Mine['headed']): Asked[] =>
  q.questions.map((x, k) => ({ id: String(k), asked: x.title, text: headed(k) ? '' : x.title, options: x.options?.filter(written).map(label => ({ label })), multi: false, other: true }))

/** The message that answers it: each question over what is given to it, a choice and then the words. */
const messageOf = (q: wire.QuestionCard, given: (k: number) => string[]) => q.questions.map((x, k) => quote(x) + given(k).join('\n\n')).join('\n\n')

/** A question over its answer, in the message that is sent. */
const quote = (x: wire.QuestionCard['questions'][number]) => `> ${x.title.replaceAll('\n', '\n> ')}\n\n`

/** What was asked, to read only. */
function Choices({ q, headed }: { q: wire.QuestionCard; headed: Mine['headed'] }) {
  return q.questions.map((x, k) => (
    <div key={k} className="text-sm wrap-anywhere" data-question={k}>
      {!headed(k) && <p className="whitespace-pre-wrap">{visible(x.title)}</p>}
      {x.options && (
        <ul className="list-disc pl-5">
          {x.options.map((o, i) => <li key={i}>{visible(o)}</li>)}
        </ul>
      )}
    </div>
  ))
}
