// The picked task's panel (page.md 5.1a): what it draws of the service's answer for each kind and
// state, what it reads, and what of it moves when more comes. The cases of additions and of the
// trace are the present page's, carried.
import { act, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Refused } from '../../api/client'
import { Live } from '../../api/live'
import { LiveContext } from '../../api/useLive'
import type { Agent, Line, TaskDetail, TaskOne, TaskRow } from '../../api/wire'
import type { Address } from '../../app/address'
import { ShowConversation } from '../../app/showConversation'
import { SharedNeeds, type AllNeeds } from '../../attention/shared'
import { SharedAgents } from '../../chat/agents'
import { TaskPanel } from './Panel'
;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const got = vi.hoisted(() => ({ task: undefined as unknown, message: undefined as unknown, went: [] as unknown[] }))
vi.mock('../../api/calls', () => ({
  taskWhole: async () => {
    if (got.task instanceof Error) throw got.task
    return got.task
  },
  message: async () => {
    if (got.message instanceof Error) throw got.message
    return got.message
  },
}))
vi.mock('../../app/route', () => ({ go: (a: unknown) => got.went.push(a) }))

const ID = (n: number) => `0193a000-0000-7000-8000-00000000000${n}`
const at: Extract<Address, { kind: 'intent' }> = { kind: 'intent', project: 'p', intent: 'i1', task: ID(1) }
const row = (n: number, o: Partial<TaskRow> = {}): TaskRow => ({ id: ID(n), intent: 'i1', no: n, line: 'l1', kind: 'implement', title: `task ${n}`, state: 'doing', agent: 'w', blind: false, after: [], ...o })
const rows = [row(1), row(2), row(3, { kind: 'review' })]
const whole = (o: Partial<TaskDetail> = {}, names?: TaskOne['names']): TaskOne => ({
  task: {
    ...row(1), text: 'Build the adapter', thread_root: 'm1', reviews: null, reviewed_sha: null, cause: null, asked: { harness: 'claude', model: 'opus' }, ran_model: null, delivery: null, result: null,
    delivery_note: null, evidence: [], findings: [], notes: [], predecessor_dropped: false, ...o,
  } as TaskDetail,
  names,
})
const worker = (o: Partial<Agent> = {}): Agent => ({
  id: 'w', machine: 'm', project: 'p', intent: 'i1', role: 'worker', name: 'worker-3', harness: 'claude', model: null, generation: 1, turn: 0, state: 'working',
  state_since_ms: 0, unusable_reason: null, unusable_since_ms: null, started_by: null, start_error: null, runs_model: null, runs_version: null, closed_generation: null, blind: null, start_again: false, situation: { row: 'idle' }, ...o,
})
const note = (n: number, text: string, by = 'lead') => ({ id: `n${n}`, intent: 'i1', task: ID(1), by, text, at: `2026-11-20T1${n}:00:00Z` })
const line = { id: 'l1', branch: 'feat/a', title: 'a' } as Line
const NAMES: TaskOne['names'] = { lead: { kind: 'agent', name: 'lead-14' } }

beforeAll(async () => void (await import('@/content/Markdown')))
let host: HTMLDivElement, root: Root, live: Live
const show = vi.fn()
beforeEach(() => {
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  live = new Live({ hidden: () => false }, () => 0)
  got.went.splice(0)
  show.mockClear()
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})
const settle = () => act(async () => await new Promise(r => setTimeout(r, 0)))
async function draw(answer: unknown, { agent = worker(), approvals = [] as unknown[], node = undefined as ReactNode } = {}) {
  got.task = answer
  const agents = { byId: new Map([['w', agent]]), error: undefined, retry: () => {} }
  const needs = { data: { approvals } as unknown as AllNeeds, error: undefined, retry: () => {} }
  await act(async () =>
    root.render(
      <TooltipProvider>
        <LiveContext.Provider value={live}>
          <SharedAgents.Provider value={{ project: 'p', intent: 'i1', agents }}>
            <SharedNeeds.Provider value={needs}>
              <ShowConversation.Provider value={show}>{node ?? <TaskPanel key={live as never} address={at} task={ID(1)} intentNo={14} lines={[line]} rows={rows} narrow={false} />}</ShowConversation.Provider>
            </SharedNeeds.Provider>
          </SharedAgents.Provider>
        </LiveContext.Provider>
      </TooltipProvider>,
    ),
  )
  await settle()
}
/** The task as it is read again on a notice. */
async function again(answer: unknown) {
  got.task = answer
  await act(async () => {
    live.notice({ kinds: ['work'] } as never)
    await new Promise(r => setTimeout(r, 250))
  })
}
const input = () => host.querySelector('[data-io="input"]')!
const output = () => host.querySelector('[data-io="output"]')!
const head = () => host.querySelector('[data-panel-head]')!
const press = (e: Element | null) => act(async () => (e as HTMLElement).click())

describe('its head', () => {
  it('says the kind, the agent and the state, what it runs, its name, title, branch and what it comes after', async () => {
    await draw(whole({ after: [ID(2)] }))
    expect(head().textContent).toContain('Implement · worker-3 · In progress')
    expect(head().textContent).toContain('claude · opus')
    expect(head().textContent).toContain('i14#1task 1· feat/a')
    await press(head().querySelector(`[data-chip="task"][data-id="${ID(2)}"]`))
    expect(got.went.pop()).toMatchObject({ kind: 'intent', intent: 'i1', task: ID(2) })
  })

  it('says since when its agent is idle on it, only while it is under way', async () => {
    await draw(whole(), { agent: worker({ state: 'idle', state_since_ms: 1_000 }) })
    expect(head().textContent).toContain('idle since')
    act(() => root.render(null))
    await draw(whole({ state: 'delivered', delivery_note: 'done' }), { agent: worker({ state: 'idle' }) })
    expect(head().textContent).not.toContain('idle since')
  })

  it.each([
    [{ asked: { harness: 'codex', model: null } }, 'codex · model not given'],
    [{ asked: null }, 'claude · model not given'],
    [{ asked: null, agent: 'closed' }, 'harness not known · model not given'],
    [{ ran_model: 'opus-5' }, 'claude · opus-5 · started with opus'],
  ] as [Partial<TaskDetail>, string][])('says what was not known, not given, or another than it was started with', async (o, said) => {
    await draw(whole(o))
    expect(host.querySelector('[aria-label="Its agent: harness and model"]')!.textContent).toBe(said)
  })

  it('has the violet ground for a gate that waits, and for nothing else', async () => {
    await draw(whole({ kind: 'gate', state: 'waiting', agent: null }))
    expect(head().hasAttribute('data-you')).toBe(true)
    act(() => root.render(null))
    await draw(whole({ kind: 'gate', state: 'answered', agent: null }))
    expect(head().hasAttribute('data-you')).toBe(false)
  })
})

describe('a request its agent waits on', () => {
  const need = (task: string | null) => ({ approval: { id: 'a1', card: 'm9', kind: 'command', summary: 'rm' }, agent: 'w', agent_name: 'worker-3', task: task && { id: task, name: 'x' }, intent: 'i1', project: 'p', since: '' })

  it('is one line that opens its card in the task\'s thread, and shows the conversation', async () => {
    await draw(whole(), { approvals: [need(ID(2)), need(ID(1))] })
    const line = head().querySelector('[data-waits]')!
    expect(line.textContent).toBe('worker-3 asks to run a command · open the card')
    await press(line.querySelector('button'))
    expect(got.went.pop()).toMatchObject({ task: ID(1), message: 'm9' })
    expect(show).toHaveBeenCalledOnce()
  })

  it('of another task, or of none, says nothing here; its place is there all the same', async () => {
    await draw(whole(), { agent: worker({ state: 'blocked' }), approvals: [need(ID(2)), need(null)] })
    expect(head().querySelector('[data-waits]')!.textContent).toBe('')
  })
})

describe('its input', () => {
  it('has each addition under the text, oldest first, with who and when; its writer by name though closed', async () => {
    await draw(whole({ notes: [note(0, 'Also cover the Codex adapter'), note(1, 'And keep the old flag', 'w')] }, NAMES))
    expect(input().textContent).toContain('Build the adapter')
    const list = [...input().querySelectorAll('ul[aria-label="Added to what it asks"] > li')].map(l => l.textContent)
    expect(list).toHaveLength(2)
    expect(list[0]).toMatch(/lead-14 added to what it asks · .+Also cover the Codex adapter/)
    expect(list[1]).toMatch(/worker-3 added to what it asks · .+And keep the old flag/)
  })

  it('has no list for a task with none', async () => {
    await draw(whole())
    expect(input().querySelector('ul')).toBeNull()
  })

  it.each(['implement', 'gate'] as const)('%s: an addition that comes while it is open is held for a narrow panel, behind a line whose place was there', async kind => {
    await draw(whole({ kind, notes: [note(0, 'first')] }, NAMES))
    expect(input().querySelector('[data-came-place]')).not.toBeNull()
    await again(whole({ kind, notes: [note(0, 'first'), note(1, 'second')] }, NAMES))
    expect(input().querySelectorAll('[data-held]')).toHaveLength(1)
    const came = input().querySelector('[data-came]')!
    expect(came.textContent).toBe('1 new addition')
    await press(came)
    expect(input().querySelectorAll('[data-held], [data-came]')).toHaveLength(0)
    expect(input().textContent).toContain('second')
  })

  it.each(['implement', 'review', 'gate'] as const)('%s: names the finding that caused it, and opens its review', async kind => {
    await draw(whole({ kind, cause: 'f1', cause_finding: { id: 'f1', task: ID(3), no: 2, level: 'p2', text: 'The clock is read twice', state: 'accepted', decided_note: null, fix_task: null } }))
    const cause = input().querySelector('[data-cause] button')!
    expect(cause.textContent).toBe('ReviewP2finding 2The clock is read twice')
    await press(cause)
    expect(got.went.pop()).toMatchObject({ task: ID(3) })
  })

  it("a review names the task it looks at and the commit; one of no task has no such line", async () => {
    await draw(whole({ kind: 'review', reviews: ID(2), reviewed_sha: 'a1b2c3d4e5' }))
    expect(input().textContent).toContain('Changes from i14#2 task 2 · a1b2c3d4')
    act(() => root.render(null))
    await draw(whole({ kind: 'review' }))
    expect(input().textContent).not.toContain('Changes from')
  })

  it('a gate says that a task before it was dropped', async () => {
    await draw(whole({ kind: 'gate', state: 'waiting', agent: null, predecessor_dropped: true }))
    expect(input().textContent).toContain('The task before it was dropped')
  })

  it('draws ids as chips by the names of the read; without names (a blind reader) as written', async () => {
    const text = `see ${ID(2)} and ${ID(9)}`
    await draw(whole({ text }, { [ID(2)]: { kind: 'task', name: 'i14#2', title: 'task 2', intent: 'i1', earlier: false }, [ID(9)]: { kind: 'not_here' } }))
    expect(input().querySelector('[data-chip="task"]')!.textContent).toBe('i14#2 task 2')
    expect(input().querySelector('[data-chip="not_here"]')!.textContent).toBe('0193a000 not here')
    act(() => root.render(null))
    await draw(whole({ text }))
    expect(input().querySelector('[data-chip]')).toBeNull()
    expect(input().textContent).toContain(ID(2))
  })
})

describe('its output', () => {
  it.each([
    [{ state: 'todo' }, 'Not started yet.'],
    [{ state: 'doing' }, 'Not delivered yet.'],
    [{ state: 'delivered', delivery_note: 'It refreshes now' }, 'It refreshes nowNo tests run'],
    [{ kind: 'research', state: 'delivered', delivery_note: 'It is so' }, 'It is so'],
    [{ kind: 'review', state: 'delivered', delivery_note: 'x' }, 'Its findings and its note are in its thread.'],
    [{ kind: 'gate', state: 'waiting', agent: null }, 'It is answered in its thread.'],
  ] as [Partial<TaskDetail>, string][])('%o', async (o, said) => {
    await draw(whole(o))
    expect(output().textContent).toBe(`Output${said}`)
  })

  it.each(['implement', 'review', 'gate'] as const)('%s: has each check with its command and its result, saying neither passed nor failed', async kind => {
    await draw(whole({ kind, evidence: [{ id: 'e1', task: ID(1), by: 'w', command: 'cargo test', result: '12 passed' }] }))
    expect(output().querySelector('li')!.textContent).toBe('cargo test12 passed')
    expect(output().querySelector('[data-result]')).toBeNull()
  })

  it('reads a long note whole, with the names of its message', async () => {
    got.message = { message: { text: `the end: ${ID(2)}` }, names: { [ID(2)]: { kind: 'task', name: 'i14#2', title: 'task 2', intent: 'i1', earlier: false } } }
    await draw(whole({ state: 'delivered', delivery: 'm5', delivery_note: 'the beginning', delivery_long: true }))
    await settle()
    expect(output().textContent).toContain('the end: i14#2 task 2')
    expect(output().textContent).not.toContain('the beginning')
  })

  it('keeps the beginning of a long note whose rest could not be read, and offers to read again', async () => {
    got.message = new Refused(500, { code: 'x', message: 'broken' } as never)
    await draw(whole({ state: 'delivered', delivery: 'm5', delivery_note: 'the beginning', delivery_long: true }))
    await settle()
    expect(output().textContent).toContain('the beginning')
    expect(output().querySelector('[data-failed] button')).not.toBeNull()
  })
})

describe('the read', () => {
  it('"not here" for a refusal and for a task of another intent, and nothing of it; it closes', async () => {
    await draw(new Refused(404, { code: 'work.not_here', message: 'no such task' } as never))
    expect(host.querySelector('[data-not-here]')).not.toBeNull()
    act(() => root.render(null))
    await draw(whole({ intent: 'i2' }))
    expect(host.querySelector('[data-not-here]')).not.toBeNull()
    expect(host.textContent).not.toContain('task 1')
    await press(host.querySelector('[data-close]'))
    expect(got.went.pop()).toMatchObject({ view: 'flow', task: undefined })
  })

  it('closed, by ✕ or Esc, it unpicks the task and stays on the flow', async () => {
    await draw(whole())
    await press(host.querySelector('[data-close]'))
    act(() => void document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })))
    expect(got.went).toHaveLength(2)
    for (const a of got.went) expect(a).toMatchObject({ kind: 'intent', intent: 'i1', view: 'flow', task: undefined })
  })
})
