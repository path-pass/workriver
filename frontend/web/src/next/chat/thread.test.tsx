// A thread in place of the channel (page.md 7.1): the way back and Esc; a task's thread and its
// head; "not here" when the task cannot be read.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Refused } from '../api/client'
import type { Way } from '../api/calls'
import { Live, READ_EVERY_MS } from '../api/live'
import type { ChatPage, Message } from '../api/messages'
import type { Agent, TaskDetail, TaskRow } from '../api/wire'
import { LiveContext } from '../api/useLive'
import { OrderContext, type Order } from '../app/order'
import { Right } from '../app/Right'
import { SharedProjects, type Projects } from '../projects/shared'
import { Outboxes, OutboxesContext, pendingId } from './outbox'
import { Seen } from './seen'
import { Conversation, TaskThread, Thread, type Talk } from './Thread'
import { ShowBetweenAgents } from './Channel'
;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const got = vi.hoisted(() => ({ task: undefined as unknown, roots: [] as string[], root: async (_: string): Promise<unknown> => ({ record: null }), chat: [] as unknown[], page: undefined as undefined | ((way: Way) => ChatPage), rows: [] as Message[] }))
vi.mock('../api/calls', () => ({
  intent: vi.fn(), liveAgents: async () => [], closedAgents: async () => [],
  task: async () => {
    if (got.task instanceof Error) throw got.task
    return got.task
  },
  tasks: async () => [dep],
  message: async (id: string) => {
    got.roots.push(id)
    return { message: await got.root(id) }
  },
  chat: async (c: unknown, way: Way): Promise<ChatPage> => {
    got.chat.push(c)
    if (got.page) return got.page(way)
    return { messages: got.rows.slice(Number(way.after ?? 0)), upto: String(got.rows.length) }
  },
  unread: async () => ({ items: [] }),
  beginnings: async (ids: string[]) => got.rows.filter(m => ids.includes(m.id)),
  takeBack: async (id: string) => {
    const i = got.rows.findIndex(m => m.id === id)
    const m = got.rows[i]!
    got.rows[i] = { ...m, delivery: { ...m.delivery!, word: 'taken_back', take_back: null } }
    return { message: got.rows[i] }
  },
}))

const dep: TaskRow = { id: 'dep', intent: 'i1', no: 3, line: 'l1', kind: 'implement', title: 'the schema', state: 'delivered', agent: null, blind: false, after: [] }
const worker: Agent = {
  id: 'w', machine: 'm', project: 'p', intent: 'i1', role: 'worker', name: 'worker-3', harness: 'codex', model: null, generation: 1, turn: 0, state: 'working',
  state_since_ms: 0, unusable_reason: null, unusable_since_ms: null, started_by: null, start_error: null, runs_model: null, runs_version: null, closed_generation: null, blind: null, start_again: false, situation: { row: 'idle' },
}
const detail = (o: Partial<TaskDetail> = {}): TaskDetail => ({
  id: 't5', intent: 'i1', no: 5, line: 'feat/offline', kind: 'review', title: '冲突提示', state: 'doing', agent: 'w', blind: true, after: ['dep'], text: 'x',
  thread_root: 'root5', made_at: '2026-11-21T10:00:00Z', reviews: null, reviewed_sha: null, causes: [], asked: { harness: 'codex', model: 'gpt-x' }, ran_model: null, delivery: null, delivery_note: null, notes: [],
  evidence: [{ id: 'e1', task: 't5', by: 'w', command: 'pnpm test', result: '12 passed', outcome: 'passed' }], result: null, findings: [], predecessor_dropped: false, ...o,
})

// The box is the input box's tests' (composer.test.tsx): these threads take no messages.
const talk = (): Talk => ({ agents: { byId: new Map([[worker.id, worker]]), error: undefined, retry: () => {} }, outboxes: new Outboxes(), open: false, ready: true })

let host: HTMLDivElement, root: Root, live: Live
beforeEach(() => {
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  live = new Live({ hidden: () => false }, () => 0)
  got.page = undefined
  got.chat.splice(0)
  got.rows.splice(0)
  got.roots.splice(0)
  got.root = async () => ({ record: null })
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
  vi.restoreAllMocks()
  vi.useRealTimers()
})
const show = (n: React.ReactNode) =>
  act(async () =>
    root.render(
      <TooltipProvider>
        <LiveContext.Provider value={live}><OutboxesContext.Provider value={new Outboxes()}>{n}</OutboxesContext.Provider></LiveContext.Provider>
      </TooltipProvider>,
    ),
  )
const flush = () => act(async () => await new Promise(r => setTimeout(r, 0)))

describe('messages between agents', () => {
  const of = { project: 'p', intent: 'i1' }
  const notice = (id: string, change: Partial<Message> = {}): Message => ({
    id, project: 'p', place: { channel: { kind: 'intent', id: 'i1' }, root: null }, author: { kind: 'system' },
    kind: 'system', text: id, long: false, record: null, recipient: 'agent:w', created_at: '2026-12-10T08:00:00Z',
    pos: got.rows.length + 1, replies: 0, replies_shown: 0, draft: null, attachments: [], ...change,
  })
  const drawn = () => [...host.querySelectorAll<HTMLElement>('[data-row]')].map(e => e.querySelector('[data-folded]')?.textContent ?? e.dataset.row)

  it('uses the author and recipient alone, keeping work cards and watching the same unread messages', async () => {
    const watch = vi.spyOn(Seen.prototype, 'watch')
    const user = notice('user', { recipient: 'human' })
    got.rows.push(
      notice('direct'), notice('role', { recipient: 'teamlead' }), notice('manager', { recipient: 'manager' }),
      user, notice('record', { recipient: null }), notice('mine', { author: { kind: 'user' }, kind: 'text' }),
      notice('handoff', { author: { kind: 'agent', agent: 'w' }, recipient: 'manager', record: { kind: 'line', id: 'l' } }),
    )
    await show(<Conversation about="i14 offline" of={of} talk={talk()} />)
    expect(drawn()).toEqual(['3 folded', 'user', 'record', 'mine', '1 folded'])
    expect(watch.mock.calls.map(c => c[2])).toEqual(['user'])
    expect(got.rows).toHaveLength(7)
  })

  it('a press on a run shows it where it is, that run alone, also after a jump; one that comes later is folded', async () => {
    got.rows.push(notice('a'), notice('b'), notice('mine', { author: { kind: 'user' } }), notice('c'))
    const channel = <Conversation about="i14 offline" of={of} talk={talk()} />
    await show(channel)
    expect(drawn()).toEqual(['2 folded', 'mine', '1 folded'])
    const line = host.querySelector<HTMLButtonElement>('[data-folded]')!
    line.focus()
    await act(async () => line.click())
    expect(drawn()).toEqual(['a', 'b', 'mine', '1 folded'])
    expect(host.contains(document.activeElement), 'the keyboard is still in the list').toBe(true)
    got.rows.push(notice('d'))
    await act(async () => {
      live.notice({ kinds: ['chat'] })
      await new Promise(r => setTimeout(r, READ_EVERY_MS + 20))
    })
    expect(drawn()).toEqual(['a', 'b', 'mine', '2 folded'])
    await show(<Conversation about="i14 offline" of={of} at="mine" talk={talk()} />)
    expect(drawn()).toEqual(['a', 'b', 'mine', '2 folded'])
  })

  it('the switch on shows every message, with no line', async () => {
    got.rows.push(notice('a'), notice('mine', { author: { kind: 'user' } }))
    await show(<ShowBetweenAgents value><Conversation about="i14 offline" of={of} talk={talk()} /></ShowBetweenAgents>)
    expect(drawn()).toEqual(['a', 'mine'])
  })

  it('shows the link target and a root with a reply that is shown in a channel, and folds the rest', async () => {
    got.rows.push(notice('other'), notice('target'), notice('root', { replies: 1, replies_shown: 1 }), notice('talk', { replies: 2, replies_shown: 0 }))
    await show(<Conversation about="i14 offline" of={of} at="target" talk={talk()} />)
    expect(drawn()).toEqual(['1 folded', 'target', 'root', '1 folded'])
    expect(host.querySelector('[data-at]')?.getAttribute('data-message')).toBe('target')
  })

  it('keeps the open root and folds a notice among replies', async () => {
    const place = { channel: { kind: 'intent' as const, id: 'i1' }, root: 'root' }
    got.rows.push(notice('root', { replies: null }), notice('reply', { place }), notice('human', { place, recipient: 'human' }))
    await show(<Thread of={of} root="root" back={{ go: () => {} }} talk={talk()} />)
    expect(drawn()).toEqual(['root', '1 folded', 'human'])
  })

  it.each([false, true])('shows a folded root when its first reply that is shown comes (another row on its page: %s)', async mixed => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      // The newest page ends just below the view once the older one has arrived.
      const below = this.dataset.row === 'below' && host.querySelector('[data-row="shown"]')
      return new DOMRect(0, below ? 240 : 0, 320, this.hasAttribute('data-row') ? 40 : 240)
    })
    vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(240)
    const hidden = notice('root', { pos: 2 })
    const visible = notice('shown', { pos: 1, recipient: null })
    const newest = mixed ? [hidden, notice('below', { pos: 3, recipient: null })] : [hidden]
    got.rows.push(visible, ...newest)
    got.page = way => way.before === 'older'
      ? { messages: [visible], upto: '1' }
      : way.after ? { messages: [], upto: '2' } : { messages: newest, older: 'older', upto: 'end' }
    await show(<Conversation about="i14 offline" of={of} talk={talk()} />)
    expect(drawn()).toEqual(mixed ? ['shown', '1 folded', 'below'] : ['shown', '1 folded'])
    got.rows[1] = { ...hidden, replies: 1, replies_shown: 1 }
    await act(async () => {
      live.notice({ kinds: ['chat'] })
      await vi.advanceTimersByTimeAsync(READ_EVERY_MS)
    })
    expect(drawn()).toEqual(mixed ? ['shown', 'root', 'below'] : ['shown', 'root'])
  })

  it('reads beyond entirely folded pages in both directions by the positions received', async () => {
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      const k = [...host.querySelectorAll('[data-row]')].indexOf(this)
      return k < 0 ? new DOMRect(0, 0, 320, 240) : new DOMRect(0, k * 28, 320, 28)
    })
    vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(240)
    const asked: Way[] = []
    got.page = way => {
      asked.push(way)
      if (way.before === 'back') return { messages: [notice('older', { recipient: 'human' })], upto: 'a' }
      if (way.after === 'next') return { messages: [notice('later', { recipient: null })], upto: 'z' }
      return { messages: [notice('hidden')], older: 'back', newer: 'next', upto: 'unused' }
    }
    await show(<Conversation about="i14 offline" of={of} talk={talk()} />)
    await flush()
    expect(drawn()).toEqual(['older', '1 folded', 'later'])
    expect(asked).toEqual([{}, { before: 'back' }, { after: 'next' }])
  })
})

describe('a thread', () => {
  it('shows a take-back after a written reply replaces its draft in place without a scroll or resize', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      if (this.hasAttribute('data-row')) return new DOMRect(0, this.dataset.row === 'root' ? 0 : 40, 320, 40)
      return new DOMRect(0, 0, 320, 240)
    })
    const notice = (kind: 'chat' | 'deliveries') => act(async () => {
      live.notice({ kinds: [kind] })
      await vi.advanceTimersByTimeAsync(READ_EVERY_MS)
    })
    const first: Message = {
      id: 'root', project: 'p', place: { channel: { kind: 'intent', id: 'i1' }, root: null }, author: { kind: 'user' },
      kind: 'text', text: 'start', long: false, record: null, recipient: 'teamlead', created_at: '2026-12-10T08:00:00Z',
      pos: 1, replies: null, replies_shown: null, draft: null, attachments: [],
    }
    got.rows.push(first)
    const draft = 'd'
    const message: Message = {
      ...first, id: pendingId(draft), draft, pos: 0, text: 'reply', place: { ...first.place, root: first.id },
      delivery: { kind: 'message', agent: '', word: 'not_delivered', reason: null, beside: null, since: null, take_back: null },
    }
    const outboxes = new Outboxes(async () => {
      got.rows.push({ ...message, id: 'reply', pos: 2, delivery: { ...message.delivery!, agent: 'lead', take_back: 'offered' } })
      return 'reply'
    })
    const of = { project: 'p', intent: 'i1', root: first.id }
    await show(<Thread of={of} root={first.id} back={{ go: () => {} }} talk={{ ...talk(), outboxes }} />)
    await act(async () => outboxes.of(of).add({
      draft, message, post: async () => ({ to: { channel: 'intent', id: of.intent, root: of.root }, text: message.text, draft, files: [] }),
    }))
    const row = host.querySelector('[data-row="draft:d"]')
    expect(row).not.toBeNull()
    await notice('chat')
    expect(host.querySelector('[data-row="reply"]')).toBe(row)
    await act(async () => row!.querySelector<HTMLButtonElement>('[data-take-back="offered"]')!.click())
    await notice('deliveries')
    expect(row!.querySelector('[data-state]')?.getAttribute('data-state')).toBe('taken_back')
  })

  it('replaces the channel: "← i14 channel" on top, the list on its root; Esc goes back, but not from a field', async () => {
    const back = vi.fn()
    await show(<Thread of={{ project: 'p', intent: 'i1' }} root="r1" back={{ intent: 'i14', go: back }} talk={talk()} />)
    await flush()
    expect(host.querySelector('[data-back]')!.textContent).toBe('← i14 channel')
    expect(got.chat).toEqual([{ channel: 'intent', id: 'i1', root: 'r1' }])
    const field = document.createElement('textarea')
    host.append(field)
    field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))
    expect(back).not.toHaveBeenCalled()
    document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))
    expect(back).toHaveBeenCalledTimes(1)
  })
})

describe("a task's thread", () => {
  it.each(['implement', 'research', 'review', 'gate'] as const)("%s: its head is the task's name in one line, over the list on its root; its facts are in its panel", async kind => {
    got.task = detail({ kind, blind: false })
    await show(<TaskThread of={{ project: 'p', intent: 'i1' }} task="t5" back={{ intent: 'i14', go: () => {} }} talk={talk()} />)
    await vi.waitFor(() => expect(host.querySelector('[data-task-head]')).not.toBeNull())
    await flush()
    const head = host.querySelector('[data-task-head="t5"]')!
    expect(head.textContent).toBe('i14#5 冲突提示')
    expect(got.chat).toEqual([{ channel: 'intent', id: 'i1', root: 'root5' }])
    expect(host.querySelector('[data-failed]')).toBeNull()
  })

  // From "needs you" beside another view, from the channel, by an address: the middle has not picked the task.
  const opened = (o: Partial<Talk> = {}, of: { project: string; intent?: string } = { project: 'p', intent: 'i1' }) =>
    show(<Thread of={of} root="root5" back={{ intent: of.intent && 'i14', go: () => {} }} talk={{ ...talk(), ...o }} />)
  const card = { record: { kind: 'task', id: 't5', task: { id: 't5', intent: 'i1', no: 5, title: '冲突提示', thread_root: 'root5' } } }

  it('opened by its root alone it has its head, and takes a message to its blind worker', async () => {
    got.root = async () => card
    const blind = { ...worker, blind: 't5' }, other = { ...worker, id: 'w2', name: 'worker-4', blind: 't6' }
    await opened({ open: true, agents: { byId: new Map([[blind.id, blind], [other.id, other]]), error: undefined, retry: () => {} } })
    await vi.waitFor(() => expect(host.querySelector('[data-task-head="t5"]')?.textContent).toBe('i14#5 冲突提示'))
    expect([got.roots, got.chat]).toEqual([['root5'], [{ channel: 'intent', id: 'i1', root: 'root5' }]])
    await act(async () => host.querySelector<HTMLButtonElement>('[data-recipient-chip]')!.click())
    const pick = (id: string) => document.querySelector<HTMLButtonElement>(`[data-pick="agent:${id}"]`)!.disabled
    expect([pick('w'), pick('w2')]).toEqual([false, true])
  })

  const line = () => host.querySelector('textarea')!.placeholder
  const over = () => host.querySelector('[data-about]')!.textContent

  it("the box says what it is for: the task's number and title; asks while it waits for the user, replies once an agent said something to them, writes else", async () => {
    got.root = async () => card
    const order = { waits: (of: string) => of === 't5' } as unknown as Order
    await show(<OrderContext.Provider value={order}><Thread of={{ project: 'p', intent: 'i1' }} root="root5" back={{ intent: 'i14', go: () => {} }} talk={{ ...talk(), open: true }} /></OrderContext.Provider>)
    await vi.waitFor(() => expect([over(), line()]).toEqual(['i14#5 冲突提示', 'Ask teamlead']))
    await opened({ open: true })
    await vi.waitFor(() => expect([over(), line()]).toEqual(['i14#5 冲突提示', 'Write to teamlead']))
    got.rows.push({ id: 'said', project: 'p', place: { channel: { kind: 'intent', id: 'i1' }, root: 'root5' }, author: { kind: 'agent', agent: 'w' }, kind: 'text', text: 'said', long: false, record: null, recipient: 'human', created_at: '2026-12-10T08:00:00Z', pos: 1, replies: null, replies_shown: null, draft: null, attachments: [] })
    await act(async () => root.render(<></>))
    await opened({ open: true })
    await vi.waitFor(() => expect(line()).toBe('Reply to teamlead'))
    // A question's card is to nobody, and is one all the same.
    const asked = (state: string) => ({ ...(got.rows.at(-1) as object), recipient: null, record: { kind: 'question', id: 'w', question: { state, opening: 1, at: '2026-12-10T08:00:00Z', questions: [{ title: 'Which colour?' }] } } }) as Message
    for (const [state, says] of [['open', 'Ask teamlead'], ['settled', 'Reply to teamlead']] as const) {
      got.rows = [asked(state)]
      await act(async () => root.render(<></>))
      await opened({ open: true })
      await vi.waitFor(() => expect(line()).toBe(says))
    }
  })

  it("the box of any other thread says its first sentence, in a project's channel too", async () => {
    got.root = async () => ({ record: null, text: '## The **port** moves\n\nOn Monday.' })
    await opened({ open: true }, { project: 'p' })
    await vi.waitFor(() => expect([over(), line()]).toEqual(['The port moves', 'Write to manager']))
  })

  it("the list waits for the root, so its head moves nothing; the box does not", async () => {
    let answer = (_: unknown) => {}
    got.root = () => new Promise(ok => (answer = ok))
    got.rows.push({ id: 'said', project: 'p', place: { channel: { kind: 'intent', id: 'i1' }, root: 'root5' }, author: { kind: 'user' }, kind: 'text', text: 'said', long: false, record: null, recipient: 'teamlead', created_at: '2026-12-10T08:00:00Z', pos: 1, replies: null, replies_shown: null, draft: null, attachments: [] })
    await opened({ open: true })
    await flush()
    const box = host.querySelector('textarea')
    expect([box !== null, host.querySelector('[data-message="said"]')]).toEqual([true, null])
    await act(async () => answer(card))
    await vi.waitFor(() => expect(host.querySelector('[data-message="said"]')).not.toBeNull())
    expect(host.querySelector('[data-task-head="t5"]')).not.toBeNull()
    expect(host.querySelector('textarea')).toBe(box)
  })

  it('any other thread has none; a root that could not be read says so, with a way to read it again', async () => {
    await opened()
    await flush()
    expect([host.querySelector('[data-task-head]'), host.querySelector('[data-failed]')]).toEqual([null, null])
    await act(async () => root.unmount())
    root = createRoot(host)
    got.root = async () => Promise.reject(new Error('the read failed'))
    await opened()
    await vi.waitFor(() => expect(host.querySelector('[data-failed]')).not.toBeNull())
    got.root = async () => card
    await act(async () => host.querySelector<HTMLButtonElement>('[data-failed] button')!.click())
    await vi.waitFor(() => expect(host.querySelector('[data-task-head="t5"]')).not.toBeNull())
  })

  it("a thread of a project's channel is no task's: it has no head", async () => {
    await opened({}, { project: 'p' })
    await flush()
    expect(host.querySelector('[data-task-head]')).toBeNull()
    expect([got.roots, got.chat.length]).toEqual([['root5'], 1])
  })

  it('says "not here" when the task cannot be read, or is of another intent, and reads no list', async () => {
    got.task = new Refused(404, { code: 'work.not_here', message: 'no such task' } as never)
    await show(<TaskThread of={{ project: 'p', intent: 'i1' }} task="t5" back={{ intent: 'i14', go: () => {} }} talk={talk()} />)
    await vi.waitFor(() => expect(host.querySelector('[data-not-here]')).not.toBeNull())
    got.task = detail({ intent: 'other' })
    await show(<TaskThread key="2" of={{ project: 'p', intent: 'i1' }} task="t6" back={{ intent: 'i14', go: () => {} }} talk={talk()} />)
    await vi.waitFor(() => expect(host.querySelector('[data-not-here]')).not.toBeNull())
    expect(got.chat).toEqual([])
  })
})

describe("an answer on its way in a question's thread", () => {
  const of = { project: 'p', intent: 'i1', root: 'card' }
  const row = (id: string, draft: string | null): Message => ({
    id, project: 'p', place: { channel: { kind: 'intent', id: 'i1' }, root: id === 'card' ? null : 'card' }, author: { kind: 'user' },
    kind: 'text', text: id, long: false, record: null, recipient: 'agent:w', created_at: '2026-12-10T08:00:00Z',
    pos: got.rows.length + 1, replies: null, replies_shown: null, draft, attachments: [],
  })
  const drawn = () => [...host.querySelectorAll<HTMLElement>('[data-row]')].map(e => e.dataset.row)
  const no = () => Promise.reject(new Refused(422, { kind: 'invalid', code: 'x', message: 'answered', params: {} }))
  const send = (outboxes: Outboxes) =>
    outboxes.of(of).add({ draft: 'card', message: { ...row(pendingId('card'), 'card') }, post: async () => ({ to: { channel: 'intent', id: 'i1', root: 'card' }, text: 'x', draft: 'card', files: [] }), byReceipt: () => {} })
  const answer = async (post: () => Promise<unknown>) => {
    const outboxes = new Outboxes(post)
    send(outboxes)
    await show(<Conversation about="i14 offline" of={of} talk={{ ...talk(), outboxes }} />)
    await flush()
    return outboxes
  }

  it('is drawn beside the answer of another window, which has the same draft, each a row of its own', async () => {
    const error = vi.spyOn(console, 'error')
    got.rows.push(row('card', null), row('theirs', 'card'))
    await answer(no)
    expect(drawn()).toEqual(['card', 'theirs', pendingId('card')])
    expect(host.querySelector('[data-not-sent="refused"]')).not.toBeNull()
    expect(error).not.toHaveBeenCalled()
  })

  it('is the row its receipt names once that is here, also when the list had it before the receipt came', async () => {
    let receipt!: (id: string) => void
    got.rows.push(row('card', null), { ...row('mine', 'card'), long: true })
    await answer(() => new Promise(r => (receipt = r)))
    expect(drawn()).toEqual(['card', 'mine', pendingId('card')])
    const mine = host.querySelector<HTMLElement>('[data-row="mine"]')!
    const at = mine.querySelector('button')!
    at.focus()
    await act(async () => receipt('mine'))
    await flush()
    expect(drawn()).toEqual(['card', 'mine'])
    // The reader was in it: it is the row it was.
    expect(host.querySelector('[data-row="mine"]')).toBe(mine)
    expect(document.activeElement).toBe(at)
  })

  it('removed, it leaves the row of another window as it was', async () => {
    got.rows.push(row('card', null), row('theirs', 'card'))
    await answer(no)
    const theirs = host.querySelector('[data-row="theirs"]')
    await act(async () => [...host.querySelectorAll('button')].find(b => b.textContent === 'remove')!.click())
    expect(drawn()).toEqual(['card', 'theirs'])
    expect(host.querySelector('[data-row="theirs"]')).toBe(theirs)
  })

  it('becomes the written row where it stands; another sent after that, under the same draft, is a row beside it', async () => {
    const error = vi.spyOn(console, 'error')
    got.rows.push(row('card', null))
    const outboxes = await answer(async () => `m${got.rows.length}`)
    for (const id of ['m1', 'm2']) {
      const before = [...host.querySelectorAll('[data-row]')]
      expect(drawn().at(-1)).toBe(pendingId('card'))
      got.rows.push(row(id, 'card'))
      await act(async () => {
        live.notice({ kinds: ['chat'] })
        await new Promise(r => setTimeout(r, READ_EVERY_MS + 20))
      })
      expect(drawn()).toEqual(['card', 'm1', 'm2'].slice(0, got.rows.length))
      expect([...host.querySelectorAll('[data-row]')]).toEqual(before)
      if (id === 'm1') await act(async () => send(outboxes))
    }
    expect(error).not.toHaveBeenCalled()
  })
})

describe('reopening from the intent channel', () => {
  it.each([
    ['done', 'finished', 'open', true, false],
    ['delegated', 'finished', 'open', true, true],
    ['delegated', 'working', 'open', false, true],
    ['abandoned', 'finished', 'open', false, false], // Also the state of a superseded attempt.
    ['done', 'working', 'open', false, false],
    ['done', 'finished', 'archived', false, false],
  ] as const)('%s intent, %s team, %s project', async (state, team, project, reopen, box) => {
    const { intent } = await import('../api/calls')
    const of = { intent: 'i1', project: 'p' }
    const record = { id: 'i1', project: 'p', no: 1, title: 'Export', state, machine: 'm' }
    vi.mocked(intent).mockResolvedValue({ intent: record, team: { state: team } } as Awaited<ReturnType<typeof intent>>)
    // The page's list is of the open projects.
    const projects = { data: { items: project === 'open' ? [{ id: 'p', title: 'First' }] : [] }, error: undefined, retry() {} } as unknown as Projects
    const draw = (task?: string) => show(
      <SharedProjects.Provider value={projects}>
        <OutboxesContext.Provider value={new Outboxes()}>
          <Right address={{ kind: 'intent', ...of, task }} conversation={of} />
        </OutboxesContext.Provider>
      </SharedProjects.Provider>,
    )
    await draw()
    expect(host.textContent).toContain('Export')
    expect(host.textContent!.includes('Reopen')).toBe(reopen)
    expect(!!host.querySelector('[data-box]')).toBe(box)
    if (reopen) {
      expect(host.textContent).toContain(state === 'done' ? 'This intent is done.' : 'The team has finished.')
      got.task = detail()
      await draw('t5')
      expect(host.querySelector('[data-back]')).not.toBeNull()
      expect(host.textContent).not.toContain('Reopen')
    }
  })
})
