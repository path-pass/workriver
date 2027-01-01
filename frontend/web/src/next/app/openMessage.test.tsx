// A message opened by its id alone: read for its place, then gone to there (route.test.ts has
// what stays beside it). Its thread may be a task's own, told by the thread's first message.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { SignedOut } from '../api/client'
import { parse } from './address'
import { go } from './route'
import { openMessage, useOpening, useOpenMessage } from './openMessage'
import { ShowConversation } from './showConversation'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

/** What the service answers of each message, by id; `held` ones wait until the test lets them go. */
const svc = vi.hoisted(() => ({ messages: {} as Record<string, object>, held: {} as Record<string, Promise<void>>, asked: [] as string[], signedOut: '' }))
vi.mock('../api/calls', () => ({
  message: async (id: string) => {
    svc.asked.push(id)
    await svc.held[id]
    if (svc.signedOut === id) throw new SignedOut(id)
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
  svc.signedOut = ''
  svc.messages = {
    t1root: { place: { channel: I1, root: null }, record: { kind: 'task', id: 't1' } },
    talk: { place: { channel: I1, root: null } },
    inTask: { place: { channel: I1, root: 't1root' } },
    inThread: { place: { channel: I1, root: 'talk' } },
    inLost: { place: { channel: I1, root: 'gone' } },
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
  ['a thread whose first message cannot be read: no panel with it', '/p/p1?view=manager', 'inLost', '/p/p1/i/i1?thread=gone#m-inLost'],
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

it('one that is no longer wanted ends silently, also when it cannot be read', async () => {
  const letGo = hold('gone')
  const first = openMessage('gone')
  await openMessage('talk')
  letGo()
  await expect(first).resolves.toBe(false)
  expect(now()).toBe(`${AGENT}#m-talk`)
})

it.each(['inTask', 't1root'])('signed out at the read of %s, nothing opens and nothing is refused: the page goes to sign in', async id => {
  svc.signedOut = id
  await expect(openMessage('inTask')).resolves.toBe(false)
  expect(now()).toBe(AGENT)
})

describe('the user who moved meanwhile', () => {
  const to = (path: string) => {
    const u = new URL(path, window.location.origin)
    go(parse(u.pathname, u.search, u.hash))
  }
  /** Back or forward, once the browser did it. */
  const step = (by: 1 | -1) => new Promise(ok => {
    window.addEventListener('popstate', ok, { once: true })
    window.history.go(by)
  })
  it.each([
    ['went elsewhere stays there', async () => to('/machines'), '/machines'],
    ['went elsewhere and came back to the same address stays as they came', async () => (to('/machines'), to(AGENT)), AGENT],
    ['went back and forward again stays as they came', async () => (await step(-1), await step(1)), AGENT],
  ])('%s', async (_, move, end) => {
    window.history.replaceState(null, '', '/machines')
    window.history.pushState(null, '', AGENT)
    const letGo = hold('talk')
    const opening = openMessage('talk')
    await move()
    letGo()
    await opening
    expect(now()).toBe(end)
  })
})

describe('a view with links', () => {
  let root: Root, host: HTMLDivElement
  beforeEach(() => {
    host = document.createElement('div')
    root = createRoot(host)
  })
  afterEach(() => act(() => root.unmount()))
  /** One link, whose message the test changes; what it was refused beside it. */
  function Link({ m, open }: { m: string; open: (id: string) => Promise<void> }) {
    const opening = useOpening(open)
    return <button type="button" onClick={() => opening.open(m)}>{opening.refused === null ? '' : String(opening.refused)}</button>
  }
  function View({ m }: { m: string | null }) {
    const open = useOpenMessage()
    return m !== null && <Link m={m} open={open} />
  }
  const draw = (m: string | null, show = () => {}) => act(() => root.render(<ShowConversation.Provider value={show}><View m={m} /></ShowConversation.Provider>))
  const click = () => act(async () => host.querySelector('button')!.click())
  const settle = (letGo: () => void) => act(async () => {
    letGo()
    await new Promise(ok => setTimeout(ok))
  })

  it('brings the conversation into view once it went, not for a message that cannot be read, whose refusal is beside the link', async () => {
    const show = vi.fn()
    draw('gone', show)
    await click()
    expect([show.mock.calls.length, host.textContent]).toEqual([0, 'Error: no gone'])
    draw('talk', show)
    await click()
    expect([show.mock.calls.length, host.textContent, now()]).toEqual([1, '', `${AGENT}#m-talk`])
  })

  it('brings it into view as the page is then, not as it was at the click', async () => {
    const before = vi.fn(), after = vi.fn(), letGo = hold('talk')
    draw('talk', before)
    await click()
    draw('talk', after)
    await settle(letGo)
    expect([before.mock.calls.length, after.mock.calls.length]).toEqual([0, 1])
  })

  it('the last click wins from the same link too, and a late refusal of the one before is not said of it', async () => {
    const first = hold('gone'), second = hold('talk')
    draw('gone')
    await click()
    draw('talk')
    await click()
    await settle(first)
    expect(host.textContent).toBe('')
    await settle(second)
    expect(now()).toBe(`${AGENT}#m-talk`)
  })

  it('left without a change of address, what its link asked for does not open', async () => {
    const show = vi.fn(), letGo = hold('talk')
    draw('talk', show)
    await click()
    act(() => root.render(null))
    await settle(letGo)
    expect([now(), show.mock.calls.length]).toEqual([AGENT, 0])
  })

  it('left, what was asked for elsewhere still opens', async () => {
    const letGo = hold('talk')
    draw('inTask')
    await click()
    const elsewhere = openMessage('talk')
    act(() => root.render(null))
    await settle(letGo)
    await expect(elsewhere).resolves.toBe(true)
  })

  it('a link that is gone by itself meanwhile, the view still there: its message opens', async () => {
    const show = vi.fn(), letGo = hold('talk')
    draw('talk', show)
    await click()
    draw(null, show)
    await settle(letGo)
    expect([now(), show.mock.calls.length]).toEqual([`${AGENT}#m-talk`, 1])
  })
})
