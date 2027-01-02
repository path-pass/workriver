// A thread in place of the channel (page.md 7.1, decision 128): "← i14 channel" at the top,
// then the thread's list (the channel's list on its root, the root first). Esc, outside a field,
// goes back. A task's thread has a head (TaskHead.tsx): the task's name, whose facts are in its
// panel in the middle (intents/detail/); any other thread has none.
import { useCallback, useContext, useMemo, useState, type ReactNode } from 'react'
import { headingText } from '@/content/first'
import { visible } from '@/content/visible'
import { cn } from '@/lib/utils'
import * as calls from '../api/calls'
import { isNotHere } from '../api/client'
import type { Message } from '../api/messages'
import { useLive } from '../api/useLive'
import { useEscape } from '../lib/escape'
import { FailedRead, NotHere, Placeholder } from '../app/frames'
import { OrderContext } from '../app/order'
import type { Agents } from './agents'
import { CardPlace } from './cards/Card'
import { Channel, type ChannelOf } from './Channel'
import { Composer, type Kind } from './Composer'
import { toUser } from './fold'
import { Opened } from './opened'
import type { Outboxes } from './outbox'
import { TaskHead } from './TaskHead'
import { useChatText } from './text'

/** The way back: the channel's name, and the act. */
export interface Back {
  /** `i14` for an intent's channel; none for the project's. */
  intent?: string
  go(): void
}

/** What a conversation's list and its box share: the agents it names, its outboxes, whether it takes messages. */
export interface Talk {
  agents: Agents
  outboxes: Outboxes
  /** False for an ended intent's channel: it is read only. */
  open: boolean
  /** Whether the list can draw with its names and formatting, or the wait has ended. */
  ready: boolean
}

/** A conversation's list and, when it takes messages, its input box under it. `about`: what it is called, over the box. */
export function Conversation({ of, at, head, talk, intentNo, task, about, footer }: { of: ChannelOf; at?: string; head?: ReactNode; talk: Talk; intentNo?: string; task?: string; about: string; footer?: ReactNode }) {
  const waits = useContext(OrderContext)?.waits
  const [said, setSaid] = useState<Kind>('write')
  const onRead = useCallback((items: readonly Message[]) => setSaid(items.some(m => m.record?.question?.state === 'open') ? 'ask' : items.some(toUser) ? 'reply' : 'write'), [])
  const kind = of.root === undefined ? 'topic' : waits?.(task ?? of.root) ? 'ask' : said
  const outbox = talk.outboxes.of(of)
  // What the user opened in the rows, by message id: kept while this conversation is shown (a
  // jump to another of its messages too), so a row dropped with its page and read again, or
  // drawn again from the jump, is drawn as it was left.
  const opened = useMemo(() => new Opened(), [of.project, of.intent, of.root])
  return (
    <CardPlace.Provider value={{ intentNo }}>
      <div className={cn('flex min-h-0 flex-1 flex-col', of.root === undefined && 'talk-ground')}>
        <Channel key={`${of.root ?? ''}/${at ?? ''}`} of={of} at={at} head={head} agents={talk.agents} ready={talk.ready} outbox={outbox} opened={opened} onRead={onRead} />
      </div>
      {(footer || talk.open) && (
        <div className="flex-none">
          {footer}
          {talk.open && <Composer key={of.root ?? ''} kind={kind} about={about === '' ? '\u00a0' : visible(about)} place={{ ...of, intentNo, task }} agents={talk.agents} outbox={outbox} />}
        </div>
      )}
    </CardPlace.Provider>
  )
}

/** A task as its thread's head says it. */
const nameOf = (back: Back, { no, title }: { no: number; title: string }) => `${back.intent}#${no} ${title}`

/** A thread by its root. A task's own is told by that root, the task's card, whatever the middle has picked. */
export function Thread({ of, root, at, back, talk }: { of: ChannelOf; root: string; at?: string; back: Back; talk: Talk }) {
  const first = useLive(`root:${root}`, ['work'], () => calls.message(root))
  const record = first.data?.message.record
  const task = record?.kind === 'task' ? record.task : undefined
  // The list is drawn with its head, so that moves nothing; the box is there at once.
  const ready = talk.ready && (first.data !== undefined || first.error !== undefined)
  const head = first.error !== undefined ? <FailedRead error={first.error} retry={first.retry} /> : task && <TaskHead intentNo={back.intent} task={task} />
  return (
    <>
      <BackLine back={back} />
      <Conversation of={{ ...of, root }} at={at} talk={{ ...talk, ready }} intentNo={back.intent} task={task?.id} about={task ? nameOf(back, task) : first.data ? headingText(first.data.message.text) : ''} head={head} />
    </>
  )
}

/** A task's thread: its head and its list, once the task is read; "not here" when it cannot be. */
export function TaskThread({ of, task, at, back, talk }: { of: ChannelOf & { intent: string }; task: string; at?: string; back: Back; talk: Talk }) {
  const read = useLive(`task:${task}`, ['work'], () => calls.task(task))
  const d = read.data
  const notHere = (read.error !== undefined && isNotHere(read.error)) || (d !== undefined && d.intent !== of.intent)
  return (
    <>
      <BackLine back={back} />
      {notHere ? (
        <NotHere />
      ) : read.error !== undefined ? (
        <FailedRead error={read.error} retry={read.retry} />
      ) : d === undefined ? (
        <Placeholder />
      ) : (
        <Conversation of={{ ...of, root: d.thread_root }} at={at} talk={talk} intentNo={back.intent} task={task} about={nameOf(back, d)} head={<TaskHead intentNo={back.intent} task={d} />} />
      )}
    </>
  )
}

function BackLine({ back }: { back: Back }) {
  const { t } = useChatText()
  useEscape('thread', back.go)
  return (
    <div className="flex-none border-b border-line px-4 py-1.5">
      <button type="button" className="text-xs text-ink-2 hover:text-ink hover:underline" onClick={back.go} data-back="">
        {back.intent === undefined ? t('backProject') : t('back', { name: back.intent })}
      </button>
    </div>
  )
}
