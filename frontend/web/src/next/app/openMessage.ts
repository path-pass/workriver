// Opens a message known by its id alone, where it is (page.md 7.2): a row of "needs you", a
// notification, and the links of an agent's output.
import { useContext } from 'react'
import * as calls from '../api/calls'
import { goToMessage } from './route'
import { ShowConversation } from './showConversation'

let last = 0

/**
 * Reads where message `id` is and goes there; a thread whose first message is a task's card is
 * that task's own. Whether it went: not when another was asked for since, nor when the user went
 * elsewhere meanwhile. A refused read is the caller's to show.
 */
export async function openMessage(id: string): Promise<boolean> {
  const mine = ++last
  const from = window.location.href
  const { message: m } = await calls.message(id)
  const { channel, root } = m.place
  const first = channel.kind === 'intent' && root !== null ? (await calls.message(root)).message.record : null
  if (mine !== last || window.location.href !== from) return false
  goToMessage(m, first?.kind === 'task' ? first.id : undefined)
  return true
}

/** `openMessage` for a link in the middle: the conversation is brought into view with it. */
export function useOpenMessage() {
  const show = useContext(ShowConversation)
  return async (id: string) => {
    if (await openMessage(id)) show()
  }
}
