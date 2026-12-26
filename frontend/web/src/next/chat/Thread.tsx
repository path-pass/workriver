// A thread in place of the channel (page.md 7.1, decision 128): "← i14 channel" at the top,
// then the thread's list (the channel's list on its root, the root first). Esc, outside a field,
// goes back. A task's thread has a head (TaskHead.tsx); any other thread has none.
import { useEffect, useMemo, type ReactNode } from 'react'
import { isField } from '@/lib/isField'
import * as calls from '../api/calls'
import { together } from '../api/client'
import { useLive } from '../api/useLive'
import { FailedRead, isNotHere, NotHere, Placeholder } from '../app/frames'
import type { Agents } from './agents'
import { CardPlace } from './cards/Card'
import { Channel, type ChannelOf } from './Channel'
import { Composer } from './Composer'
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
}

/** A conversation's list and, when it takes messages, its input box under it. */
export function Conversation({ of, at, head, talk, intentNo, task }: { of: ChannelOf; at?: string; head?: ReactNode; talk: Talk; intentNo?: string; task?: string }) {
  const outbox = talk.outboxes.of(of)
  // What the user opened in the rows, by message id: kept while this conversation is shown (a
  // jump to another of its messages too), so a row dropped with its page and read again, or
  // drawn again from the jump, is drawn as it was left.
  const opened = useMemo(() => new Opened(), [of.project, of.intent, of.root])
  return (
    <CardPlace.Provider value={{ intentNo }}>
      <Channel key={`${of.root ?? ''}/${at ?? ''}`} of={of} at={at} head={head} agents={talk.agents} outbox={outbox} opened={opened} />
      {talk.open && <Composer key={of.root ?? ''} place={{ ...of, intentNo, task }} agents={talk.agents} outbox={outbox} />}
    </CardPlace.Provider>
  )
}

export function Thread({ of, root, at, back, talk }: { of: ChannelOf; root: string; at?: string; back: Back; talk: Talk }) {
  return (
    <>
      <BackLine back={back} />
      <Conversation of={{ ...of, root }} at={at} talk={talk} intentNo={back.intent} />
    </>
  )
}

/** A task's thread: its head and its list, once the task is read; "not here" when it cannot be. */
export function TaskThread({ of, task, at, back, talk }: { of: ChannelOf & { intent: string }; task: string; at?: string; back: Back; talk: Talk }) {
  const read = useLive(`task:${task}`, ['work'], async () => {
    const [t, tasks] = await together([calls.task(task), calls.tasks(of.intent)])
    return { task: t, tasks }
  })
  const d = read.data
  const notHere = (read.error !== undefined && isNotHere(read.error)) || (d !== undefined && d.task.intent !== of.intent)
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
        <Conversation of={{ ...of, root: d.task.thread_root }} at={at} talk={talk} intentNo={back.intent} task={task} head={<TaskHead intentNo={back.intent} task={d.task} tasks={d.tasks} />} />
      )}
    </>
  )
}

function BackLine({ back }: { back: Back }) {
  const { t } = useChatText()
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || e.defaultPrevented || isField(e.target) || document.querySelector('[role="dialog"]')) return
      back.go()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [back])
  return (
    <div className="flex-none border-b border-line px-4 py-1.5">
      <button type="button" className="text-xs text-ink-2 hover:text-ink hover:underline" onClick={back.go} data-back="">
        {back.intent === undefined ? t('backProject') : t('back', { name: back.intent })}
      </button>
    </div>
  )
}
