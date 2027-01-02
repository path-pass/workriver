// A message in a conversation (page.md 7.1): the author's mark and name (an agent: its name and
// role; the user: "you"; the system: no mark, a quieter line), its time, its recipient as a
// chip, its text as Markdown with its references drawn as chips (refs.tsx), its files
// (attachments/), its state line (section 9), and on a channel's message "reply in thread"
// with the reply count. A long
// message shows its beginning and "show all", which reads it whole. A system message with a
// record is its card (section 8, cards/); one with none is one quiet line.
import { Component, createContext, useCallback, useContext, useState, type ReactNode } from 'react'
import { visible } from '@/content/visible'
import { Who } from '@/agents/Mark'
import { cn } from '@/lib/utils'
import * as calls from '../api/calls'
import { Files } from '../attachments/Files'
import type { Message } from '../api/messages'
import type { Agent, Names } from '../api/wire'
import { FailedRead } from '../app/frames'
import { MarkdownView } from '../app/MarkdownView'
import { PICKED } from '../app/roles'
import { RefusalLine } from '../app/frames'
import { useMinute } from '../lib/clock'
import { headingOf } from './compose'
import { pendingId, type Outbox, type Pending } from './outbox'
import type { Seen } from './seen'
import { Card, type Carded } from './cards/Card'
import { CHAT_MARKDOWN, RefsContext, TOPIC_MARKDOWN, Unnamed, type Lookup } from './refs'
import { useOpened } from './opened'
import { StateLine } from './StateLine'
import { useChatText } from './text'

const DAY = 24 * 60 * 60_000

/** What a row asks of its conversation: to open a message's thread (none inside a thread). */
export const RowContext = createContext<{ openThread?: (root: string) => void }>({})

/** What the user sent from here and the list does not show written yet, by draft id (outbox.ts). */
export const PendingContext = createContext<{ outbox: Outbox; get(draft: string): Pending | undefined } | null>(null)

/** The conversation's watch of its rows to the user (seen.ts). */
export const SeenContext = createContext<Seen | null>(null)

/**
 * A row of the conversation list that cannot be drawn: one row says so with its message's id,
 * the error is logged, and the rest of the conversation draws (docs/design/next/wire.md 3: the
 * one drawn fallback). The message drawn again (a newer reading of it) is tried again.
 */
class RowBoundary extends Component<{ m: Message; children: ReactNode }, { failed: boolean; of: Message }> {
  state = { failed: false, of: this.props.m }

  static getDerivedStateFromError() {
    return { failed: true }
  }

  static getDerivedStateFromProps(props: { m: Message }, state: { failed: boolean; of: Message }) {
    return props.m !== state.of ? { failed: false, of: props.m } : null
  }

  componentDidCatch(error: unknown) {
    console.error(`message ${this.props.m.id} cannot be shown`, error)
  }

  render() {
    return this.state.failed ? <Unshown id={this.props.m.id} /> : this.props.children
  }
}

function Unshown({ id }: { id: string }) {
  const { t } = useChatText()
  return (
    <div className="px-4 py-2 text-xs text-ink-2" data-message={id} data-unshown="">
      {t('unshown', { id })}
    </div>
  )
}

/** A row of the conversation list, within its own boundary ([`RowBoundary`]). */
export function ListedRow({ m, at }: { m: Message; at: boolean }) {
  return (
    <RowBoundary m={m}>
      <MessageRow m={m} at={at} />
    </RowBoundary>
  )
}

export function MessageRow({ m, at }: { m: Message; at: boolean }) {
  const { openThread } = useContext(RowContext)
  const out = useContext(PendingContext)
  const seen = useContext(SeenContext)
  // Only a message to the user counts toward what is read: its row, and its top edge (seen.ts).
  const watch = useCallback(
    (row: HTMLDivElement | null) => (row && seen && m.recipient === 'human' ? seen.watch(row, row.firstElementChild!, m.id) : undefined),
    [seen, m.id, m.recipient],
  )
  const pending = m.draft !== null && m.id === pendingId(m.draft) ? out?.get(m.draft) : undefined
  const system = m.author.kind === 'system'
  // A topic's first sentence, and the question of a card, are its heading: over who and when.
  const topic = m.place.root === null && m.kind === 'text'
  const asked = m.place.root === null && m.record?.question ? headingOf(m.record.question.questions)?.title : undefined
  const block = openThread !== undefined && (topic || answered(m))
  return (
    <div ref={watch} className={cn('relative px-4 py-2', at && PICKED, system && 'text-ink-2')} data-message={m.id} data-at={at ? '' : undefined} data-author={m.author.kind} data-sending={pending?.state} data-talk-block={block ? '' : undefined}>
      <span className="absolute inset-x-0 top-0 h-0" data-top="" aria-hidden />
      {asked !== undefined && <p className="md-first wrap-anywhere whitespace-pre-wrap">{visible(asked)}</p>}
      <div data-topic={topic ? '' : undefined}>
        <Head m={m} />
        {m.kind === 'system' && m.record !== null ? <Card m={m as Carded} /> : <MessageText m={m} topic={topic} />}
      </div>
      {/* A gate's answer's files and a delivery's are drawn with them, in the task's panel. */}
      {m.record?.kind !== 'gate_answered' && m.record?.kind !== 'delivered' && <Files list={m.attachments} />}
      {pending && out && (pending.state === 'held' || pending.state === 'refused') ? <NotSent p={pending} outbox={out.outbox} /> : <StateLine m={m} />}
      {openThread && m.place.root === null && pending === undefined && <Reply m={m} open={openThread} />}
    </div>
  )
}

/** A card the user answers: a request, a question, a gate, a suggested change of the rules, a suggested schedule (workriver's own word on a version or on an answer shows the same record). */
const answered = ({ record: r, author }: Message) =>
  r?.kind === 'approval' || r?.kind === 'question' || (r?.kind === 'task' && r.task?.kind === 'gate') || ((r?.kind === 'rules' || r?.kind === 'schedule_suggestion') && author.kind === 'agent')

/** A post held while the service cannot be reached ("not sent yet"), or refused: send again, or remove it. */
export function NotSent({ p, outbox }: { p: Exclude<Pending, { state: 'sent' }>; outbox: Outbox }) {
  const { t } = useChatText()
  return (
    <div className="text-xs text-ink-2" data-not-sent={p.state}>
      {p.state === 'held' ? <span>{t('notSent')}</span> : <RefusalLine error={p.error} />}
      <span className="flex gap-3">
        <button type="button" className="underline underline-offset-2 hover:text-ink" onClick={() => outbox.again(p.draft)}>
          {t('sendAgain')}
        </button>
        <button type="button" className="underline underline-offset-2 hover:text-ink" onClick={() => outbox.remove(p.draft)}>
          {t('remove')}
        </button>
      </span>
    </div>
  )
}

function Head({ m }: { m: Message }) {
  const { t } = useChatText()
  const lookup = useContext(RefsContext)!
  return (
    <div className="flex min-w-0 flex-wrap items-baseline gap-x-2 text-xs text-ink-2">
      {m.author.kind === 'user' && <b className="font-[600] text-ink">{t('you')}</b>}
      {m.author.kind === 'system' && <span>{t('workriver')}</span>}
      {m.author.kind === 'agent' && <AgentName id={m.author.agent} agent={lookup.agents?.get(m.author.agent)} />}
      <When at={m.created_at} />
      {m.recipient !== null && <span data-recipient={m.recipient}>→ {recipient(m.recipient, lookup, t)}</span>}
    </div>
  )
}

/** An agent as the author: its mark, its name and its role; an agent the reader cannot see named, `Unnamed`. */
function AgentName({ id, agent }: { id: string; agent: Agent | undefined }) {
  const { t } = useChatText()
  if (agent === undefined) return <Unnamed id={id} />
  return (
    <span className="inline-flex items-baseline gap-1">
      <Who name={agent.name} />
      <b className="font-mono font-[600] text-ink">{visible(agent.name)}</b>
      <span>{t(agent.blind ? 'role.blind' : `role.${agent.role}`)}</span>
    </span>
  )
}

/** The recipient's chip: a role, "you", or an agent by its name. */
function recipient(code: string, l: Lookup, t: ReturnType<typeof useChatText>['t']): string {
  if (code === 'human') return t('you')
  if (code === 'manager' || code === 'teamlead') return t(`role.${code}`)
  const a = l.agents?.get(code.replace(/^agent:/, ''))
  return a ? visible(a.name) : code.replace(/^agent:/, '').slice(0, 8)
}

/** Relative under a day, then the date; the full time on hover (page.md 12). */
function When({ at }: { at: string }) {
  const { lang, date, when } = useChatText()
  const ms = Date.parse(at)
  const recent = Date.now() - ms < DAY
  useMinute(recent)
  const text = recent ? relative(lang, ms) : date(at, false)
  return (
    <time dateTime={at} title={when(ms)}>
      {text}
    </time>
  )
}

function relative(lang: string, ms: number): string {
  const f = new Intl.RelativeTimeFormat(lang, { numeric: 'auto' })
  const minutes = Math.round((ms - Date.now()) / 60_000)
  return Math.abs(minutes) < 60 ? f.format(minutes, 'minute') : f.format(Math.round(minutes / 60), 'hour')
}

/**
 * The text, as Markdown with its chips; a long one's beginning and "show all". `topic`: its first
 * sentence is its heading. `said`: what stands over it already, left out where it begins with it.
 */
export function MessageText({ m, topic = false, said = '' }: { m: Message; topic?: boolean; said?: string }) {
  const { t } = useChatText()
  const lookup = useContext(RefsContext)!
  // Kept outside the row: a row dropped with its page and read again shows it whole still.
  const [whole, setWhole] = useOpened<{ text: string; names?: Names } | { error: unknown } | null>(m.id, 'whole', null)
  const [asking, setAsking] = useState(false)
  const read = useCallback(async () => {
    setAsking(true)
    try {
      const got = await calls.message(m.id)
      setWhole({ text: got.message.text, names: got.names })
    } catch (error) {
      setWhole({ error })
    } finally {
      setAsking(false)
    }
  }, [m.id, setWhole])
  const shown = whole !== null && 'text' in whole ? whole : null
  const all = shown?.text ?? m.text
  // Of a long one the beginning may end within it.
  const text = all.startsWith(said) ? all.slice(said.length) : m.long && !shown && said.startsWith(all) ? '' : all
  const names = shown?.names === undefined ? lookup.names : { ...lookup.names, ...shown.names }
  return (
    <div className={cn('min-w-0 break-words', m.author.kind === 'system' ? 'text-xs' : 'text-sm')} data-text="">
      <RefsContext.Provider value={names === lookup.names ? lookup : { ...lookup, names }}>
        <MarkdownView text={text} compact extend={topic ? TOPIC_MARKDOWN : CHAT_MARKDOWN} webLinks />
      </RefsContext.Provider>
      {m.long && shown === null && (
        <button type="button" className="self-start text-xs text-you-ink underline underline-offset-2" disabled={asking} onClick={() => void read()} data-show-all="">
          {t('showAll')}
        </button>
      )}
      {whole !== null && 'error' in whole && <FailedRead error={whole.error} retry={() => void read()} />}
    </div>
  )
}

function Reply({ m, open }: { m: Message; open: (root: string) => void }) {
  const { t } = useChatText()
  const n = m.replies ?? 0
  return (
    <button type="button" className="mt-0.5 text-xs text-ink-2 hover:text-ink hover:underline" onClick={() => open(m.id)} data-reply="" data-replies={n}>
      {n > 0 ? t('replies', { count: n }) : t('reply')}
      {m.replies_unread && <span className="text-you-ink" data-unread="">{t('unread')}</span>}
    </button>
  )
}
