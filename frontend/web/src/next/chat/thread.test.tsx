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
import type { Agent, ChatPage, Message, TaskDetail, TaskRow } from '../api/wire'
import { LiveContext } from '../api/useLive'
import { Outboxes, pendingId } from './outbox'
import { TaskThread, Thread, type Talk } from './Thread'
;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const got = vi.hoisted(() => ({ task: undefined as unknown, chat: [] as unknown[], rows: [] as Message[] }))
vi.mock('../api/calls', () => ({
  task: async () => {
    if (got.task instanceof Error) throw got.task
    return got.task
  },
  tasks: async () => [dep],
  chat: async (c: unknown, way: Way): Promise<ChatPage> => {
    got.chat.push(c)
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
  thread_root: 'root5', reviews: null, reviewed_sha: null, cause: null, asked: { harness: 'codex', model: 'gpt-x' }, ran_model: null, delivery: null, delivery_note: null, notes: [],
  evidence: [{ id: 'e1', task: 't5', by: 'w', command: 'pnpm test', result: '12 passed' }], result: null, findings: [], predecessor_dropped: false, ...o,
})

// The box is the input box's tests' (composer.test.tsx): these threads take no messages.
const talk = (): Talk => ({ agents: { byId: new Map([[worker.id, worker]]), error: undefined, retry: () => {} }, outboxes: new Outboxes(), open: false })

let host: HTMLDivElement, root: Root, live: Live
beforeEach(() => {
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  live = new Live({ hidden: () => false }, () => 0)
  got.chat.splice(0)
  got.rows.splice(0)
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
        <LiveContext.Provider value={live}>{n}</LiveContext.Provider>
      </TooltipProvider>,
    ),
  )
const flush = () => act(async () => await new Promise(r => setTimeout(r, 0)))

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
      pos: 1, replies: null, draft: null, attachments: [],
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
  it("has a head with the task's facts, then the list on the task's root", async () => {
    got.task = detail()
    await show(<TaskThread of={{ project: 'p', intent: 'i1' }} task="t5" back={{ intent: 'i14', go: () => {} }} talk={talk()} />)
    await vi.waitFor(() => expect(host.querySelector('[data-task-head]')).not.toBeNull())
    await flush()
    const head = host.querySelector('[data-task-head]')!
    const field = (k: string) => head.querySelector(`[data-head="${k}"] dd`)!.textContent
    expect(head.firstElementChild!.textContent).toBe('i14#5 冲突提示')
    expect([field('kind'), field('state'), field('line')]).toEqual(['review', 'doing', 'feat/offline'])
    // A blind review's head names the worker made for it.
    expect(field('agent')).toBe('W3worker-3 blind worker')
    expect(field('after')).toBe('i14#3 the schema')
    expect([field('asked'), field('ran')]).toEqual(['codex · gpt-x', 'not reported'])
    expect(field('evidence')).toBe('pnpm test → 12 passed')
    expect(got.chat).toEqual([{ channel: 'intent', id: 'i1', root: 'root5' }])
    expect(host.querySelector('[data-failed]')).toBeNull()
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
