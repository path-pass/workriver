// What an agent asks and does not wait for (page.md 8.4, sidecar.md 5.5): its questions, answered
// here by a message of the user's to that agent, in the card's own thread (a card in a thread: in
// that thread). The answer goes the way of every message the user sends (outbox.ts), under the
// card's id as its draft, so a card has one; another word on it is written in the box. Answered,
// the card is the answer with its state line, the choices on asking.
import { useContext } from 'react'
import { visible } from '@/content/visible'
import type { Message } from '../../api/messages'
import type * as wire from '../../api/wire'
import { clean } from '../compose'
import { NotSent, MessageText } from '../Message'
import { useOpened } from '../opened'
import { drawn, useOutboxes, usePending } from '../outbox'
import { RefsContext } from '../refs'
import { StateLine } from '../StateLine'
import { useChatText } from '../text'
import type { Carded } from './Card'
import { QuestionForm } from './Question'

const MINUTE = 60_000

export function QuestionCard({ m, q }: { m: Carded; q: wire.QuestionCard }) {
  const { t, when } = useChatText()
  const asked = Date.parse(q.at)
  return (
    <>
      {/* Its output came late: the card stands where it came, and says when it was asked. */}
      {Date.parse(m.created_at) - asked >= MINUTE && <p className="text-xs text-ink-2" data-asked-at="">{t('ask.askedAt', { time: when(asked) })}</p>}
      {q.answer === undefined ? <Open m={m} q={q} /> : <Answered m={m} q={q} answer={q.answer} />}
    </>
  )
}

function Open({ m, q }: { m: Carded; q: wire.QuestionCard }) {
  const { t } = useChatText()
  const { agents } = useContext(RefsContext)!
  const agent = m.record.id
  const { channel } = m.place
  const root = m.place.root ?? m.id
  const outbox = useOutboxes().of({ project: m.project, intent: channel.kind === 'intent' ? channel.id : undefined, root })
  const sent = usePending(outbox).find(p => p.draft === m.id)
  // Of those read, one that is not there is closed: a closed manager is in no list (agents.ts).
  if (agents !== undefined && (agents.get(agent)?.state ?? 'closed') === 'closed') {
    return (
      <>
        <Choices m={m} q={q} />
        <p className="text-xs text-ink-2">{t('agent.closed')}</p>
      </>
    )
  }
  const form = { questions: q.questions.map((x, k) => ({ id: String(k), text: headed(m, k) ? '' : x.title, options: x.options?.map(label => ({ label })), multi: false, other: true })) }
  const send = (given: Record<string, string[]>) => {
    const text = q.questions.map((x, k) => quote(x) + given[k]!.join(', ')).join('\n\n')
    const recipient = `agent:${agent}` as const
    outbox.add({
      draft: m.id,
      message: drawn({ project: m.project, intent: channel.kind === 'intent' ? channel.id : undefined, root }, text, recipient, m.id),
      post: async () => ({ to: { channel: channel.kind, id: channel.id, root }, recipient, text, draft: m.id, files: [] }),
    })
  }
  return (
    <>
      {/* Not before its agent is read: a closed one would never get the card's one answer. */}
      <QuestionForm id={m.id} form={form} busy={sent !== undefined || agents === undefined} send={send} beside={t('ask.goesOn')} />
      {(sent?.state === 'held' || sent?.state === 'refused') && <NotSent p={sent} outbox={outbox} />}
    </>
  )
}

function Answered({ m, q, answer }: { m: Carded; q: wire.QuestionCard; answer: Message }) {
  const { t, when } = useChatText()
  const [open, setOpen] = useOpened(m.id, 'choices', false)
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
    </>
  )
}

/** A question over its answer, in the message that is sent. */
const quote = (x: wire.QuestionCard['questions'][number]) => `> ${x.title.replaceAll('\n', '\n> ')}\n\n`

/** Its first question is the message's heading (Message.tsx), and not said again. */
const headed = (m: Message, k: number) => k === 0 && m.place.root === null

/** What was asked, to read only. */
function Choices({ m, q }: { m: Message; q: wire.QuestionCard }) {
  return q.questions.map((x, k) => (
    <div key={k} className="text-sm" data-question={k}>
      {!headed(m, k) && <p className="wrap-anywhere whitespace-pre-wrap">{visible(x.title)}</p>}
      {x.options && (
        <ul className="list-disc pl-5">
          {x.options.map((o, i) => <li key={i}>{visible(o)}</li>)}
        </ul>
      )}
    </div>
  ))
}
