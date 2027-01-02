// Opens a message known by its id alone, where it is (page.md 7.2): a row of "needs you", a
// notification, and the links of an agent's output. Opening is a move of the page, not a write:
// it holds no control back (api/act.ts), and the last click wins.
import { useContext, useEffect, useRef, useState } from 'react'
import * as calls from '../api/calls'
import { SignedOut } from '../api/client'
import { answerable, goToAnswer, goToMessage, MOVED } from './route'
import { ShowConversation } from './showConversation'

/** The one being opened, until the page moves. `view`: where it was asked for. */
let opening: { view?: object } | null = null
for (const moved of [MOVED, 'popstate']) window.addEventListener(moved, () => (opening = null))

/**
 * Reads where message `id` is and goes there, or with `page`, from a notification, to the page of it. Whether it went: not when another was asked for
 * since, nor when the user moved the page or left `view` meanwhile; then a refusal is not told
 * either. Else a message that cannot be read is the caller's to say.
 */
export async function openMessage(id: string, view?: object, page = false): Promise<boolean> {
  const mine = (opening = { view })
  try {
    const { m, own } = page ? { m: (await calls.message(id)).message } : await read(id)
    if (opening !== mine) return false
    if (page) goToAnswer(answerable(m), { outside: true })
    else goToMessage(m, own)
    return true
  } catch (e) {
    // Signed out, the page is on its way to sign in.
    if (opening !== mine || e instanceof SignedOut) return false
    throw e
  }
}

/** The message, and the task whose own thread it is in, told by the thread's first message; none when that one cannot be read. */
async function read(id: string) {
  const { message: m } = await calls.message(id)
  const { channel, root } = m.place
  if (channel.kind !== 'intent' || root === null) return { m }
  const first = await calls.message(root).then(r => r.message.record, e => {
    if (e instanceof SignedOut) throw e
    return null
  })
  return { m, own: first?.kind === 'task' ? first.id : undefined }
}

/** `openMessage` for the links of a view: the conversation is brought into view with it, and leaving the view ends it. */
export function useOpenMessage() {
  const show = useContext(ShowConversation)
  // As the columns are when it opens, not when it was clicked.
  const view = useRef(show)
  view.current = show
  useEffect(() => () => {
    if (opening?.view === view) opening = null
  }, [])
  return async (id: string) => {
    if (await openMessage(id, view)) view.current()
  }
}

/** One link's: opens a message by `open`, with why the last one it asked for could not be, until it asks again. */
export function useOpening(open: (id: string) => Promise<void>) {
  const [refused, setRefused] = useState<unknown>(null)
  return {
    refused,
    open(id: string) {
      setRefused(null)
      open(id).catch(setRefused)
    },
  }
}
