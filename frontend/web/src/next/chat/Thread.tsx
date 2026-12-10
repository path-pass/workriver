// A thread in place of the channel (page.md 7.1, decision 128): "← i14 channel" at the top,
// then the thread's list (the channel's list on its root, the root first). Esc, outside a field,
// goes back. A task's thread has a head (TaskHead.tsx); any other thread has none.
import { useEffect } from 'react'
import { isField } from '@/lib/isField'
import * as calls from '../api/calls'
import { useLive } from '../api/useLive'
import { FailedRead, isNotHere, NotHere, Placeholder } from '../app/frames'
import { Channel, type ChannelOf } from './Channel'
import { TaskHead } from './TaskHead'
import { useChatText } from './text'

/** The way back: the channel's name, and the act. */
export interface Back {
  /** `i14` for an intent's channel; none for the project's. */
  intent?: string
  go(): void
}

export function Thread({ of, root, at, back }: { of: ChannelOf; root: string; at?: string; back: Back }) {
  return (
    <>
      <BackLine back={back} />
      <Channel key={`${root}/${at ?? ''}`} of={{ ...of, root }} at={at} />
    </>
  )
}

/** A task's thread: its head and its list, once the task is read; "not here" when it cannot be. */
export function TaskThread({ of, task, at, back }: { of: ChannelOf & { intent: string }; task: string; at?: string; back: Back }) {
  const read = useLive(`task:${task}`, ['work'], async () => {
    const [t, tasks] = await Promise.all([calls.task(task), calls.tasks(of.intent)])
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
        <Channel key={`${d.task.thread_root}/${at ?? ''}`} of={{ ...of, root: d.task.thread_root }} at={at} head={<TaskHead intentNo={back.intent} task={d.task} tasks={d.tasks} />} />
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
