// A message opened by its id alone: read for its place, then gone to there (route.test.ts has
// what stays beside it). Its thread may be a task's own, told by the thread's first message.
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { beforeEach, expect, it, vi } from 'vitest'
import { go } from './route'
import { openMessage, useOpenMessage } from './openMessage'
import { ShowConversation } from './showConversation'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

/** What the service answers of each message, by id; `held` ones wait until the test lets them go. */
const svc = vi.hoisted(() => ({ messages: {} as Record<string, object>, held: {} as Record<string, Promise<void>>, asked: [] as string[] }))
vi.mock('../api/calls', () => ({
  message: async (id: string) => {
    svc.asked.push(id)
    await svc.held[id]
    if (!svc.messages[id]) throw new Error(`no ${id}`)
    return { message: { id, project: 'p1', record: null, ...svc.messages[id] } }
  },
}))

const I1 = { kind: 'intent', id: 'i1' }, P1 = { kind: 'project' }
const now = () => window.location.pathname + window.location.search + window.location.hash
const AGENT = '/p/p1/i/i1?view=agents&agent=a1'
beforeEach(() => {
  window.history.replaceState(null, '', AGENT)
  svc.asked = []
  svc.held = {}
  svc.messages = {
    t1root: { place: { channel: I1, root: null }, record: { kind: 'task', id: 't1' } },
    talk: { place: { channel: I1, root: null } },
    inTask: { place: { channel: I1, root: 't1root' } },
    inThread: { place: { channel: I1, root: 'talk' } },
    inProject: { place: { channel: P1, root: 'ask' } },
  }
})
/** Holds the read of `id` until the answer is called. */
function hold(id: string) {
  let letGo!: () => void
  svc.held[id] = new Promise(ok => (letGo = ok))
  return letGo
}

it.each([
  ["a task's thread, in the intent shown: the agent stays", AGENT, 'inTask', `${AGENT}&thread=t1root#m-inTask`],
  ["a task's thread, from elsewhere: its panel with it", '/p/p1?view=manager', 'inTask', '/p/p1/i/i1?task=t1#m-inTask'],
  ["a thread of the channel that is no task's", '/p/p1?view=manager', 'inThread', '/p/p1/i/i1?thread=talk#m-inThread'],
  ['the channel itself', AGENT, 'talk', `${AGENT}#m-talk`],
  ["a thread of the project's channel", '/p/p1?view=manager', 'inProject', '/p/p1?view=manager&thread=ask#m-inProject'],
])('opens a message in %s', async (_, from, id, to) => {
  window.history.replaceState(null, '', from)
  await openMessage(id)
  expect(now()).toBe(to)
})

it('a message that cannot be read moves nothing, and its refusal is the caller’s', async () => {
  await expect(openMessage('gone')).rejects.toThrow('no gone')
  expect(now()).toBe(AGENT)
})

it.each([['first', ['inTask', 'talk']], ['last', ['talk', 'inTask']]])('of two asked, the last one opens, when the other is answered %s', async (_, order) => {
  const letGo: Record<string, () => void> = { inTask: hold('inTask'), talk: hold('talk') }
  const both = [openMessage('inTask'), openMessage('talk')]
  for (const id of order) {
    letGo[id]!()
    await vi.waitFor(() => expect(svc.asked).toContain(id))
    await new Promise(ok => setTimeout(ok))
  }
  await Promise.all(both)
  expect(now()).toBe(`${AGENT}#m-talk`)
})

it('the user who went elsewhere meanwhile stays there', async () => {
  const letGo = hold('talk')
  const opening = openMessage('talk')
  go({ kind: 'machines' })
  letGo()
  await opening
  expect(now()).toBe('/machines')
})

it('a link in the middle brings the conversation into view once it went, not for a message that cannot be read', async () => {
  const show = vi.fn(), root = createRoot(document.createElement('div'))
  let open!: (id: string) => Promise<void>
  const Link = () => ((open = useOpenMessage()), null)
  act(() => root.render(<ShowConversation.Provider value={show}><Link /></ShowConversation.Provider>))
  await expect(open('gone')).rejects.toThrow('no gone')
  expect(show).not.toHaveBeenCalled()
  await open('talk')
  expect(show).toHaveBeenCalledTimes(1)
  act(() => root.unmount())
})
