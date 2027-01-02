// The Talk of a page of one thing (page.md 5.4): the newest word between the user and an agent, the
// rest on asking, and one line to write in, which says who gets it. The box itself: chat/composer.test.tsx.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeAll, beforeEach, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Live } from '../api/live'
import { Refused } from '../api/client'
import type { Message } from '../api/messages'
import { LiveContext } from '../api/useLive'
import type { Agent } from '../api/wire'
import { Outboxes, OutboxesContext } from '../chat/outbox'
import type { Post } from '../api/conversation'
import { Talk } from './Talk'
;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const agent = (id: string, name: string, role: string, o = {}) => ({ id, name, role, project: 'p', intent: 'i1', state: 'idle', blind: null, ...o }) as unknown as Agent
const got = vi.hoisted(() => ({ rows: [] as unknown[], before: undefined as unknown[] | undefined, fails: undefined as unknown, agents: [] as unknown[] }))
vi.mock('../api/calls', async actual => ({
  ...(await actual<object>()),
  chat: async (_: unknown, way?: { before?: string }) => {
    if (got.fails) throw got.fails
    return { messages: way?.before ? got.before : got.rows, upto: '9', older: !way?.before && got.before ? 'then' : undefined }
  },
  unread: async () => ({ items: [] }),
  liveAgents: async () => got.agents,
  closedAgents: async () => [],
}))
beforeAll(async () => void (await import('@/content/Markdown')))

const at = { project: 'p', intent: 'i1', root: 'r1' }
let pos = 0
const said = (id: string, author: Message['author'], recipient: string | null, o: Partial<Message> = {}): Message => ({
  id, project: 'p', place: { channel: { kind: 'intent', id: 'i1' }, root: 'r1' }, author, kind: 'text', text: `words of ${id}`, long: false, record: null,
  recipient, created_at: '2026-12-28T14:02:00.000Z', pos: ++pos, replies: null, replies_shown: null, draft: null, attachments: [], ...o,
})
const user = { kind: 'user' } as const, firefox = { kind: 'agent', agent: 'w' } as const, lead = { kind: 'agent', agent: 't' } as const

let host: HTMLDivElement, root: Root, sent: Post[], live: Live
beforeEach(() => {
  localStorage.clear()
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  sent = []
  live = new Live({ hidden: () => false }, () => 0)
  got.fails = got.before = undefined
  got.agents = [agent('w', 'firefox', 'worker'), agent('t', 'kite', 'teamlead')]
  got.rows = []
})
afterEach(() => { act(() => root.unmount()); host.remove() })
type Props = Parameters<typeof Talk>[0]
const draw = async (o: Partial<Props> = {}) => {
  const outboxes = new Outboxes(p => { sent.push(p); return new Promise(() => {}) })
  await act(async () => root.render(
    <TooltipProvider><LiveContext.Provider value={live}><OutboxesContext.Provider value={outboxes}>
      <Talk of="q1" at={at} asker="w" waits open besides={['q1']} {...o} />
    </OutboxesContext.Provider></LiveContext.Provider></TooltipProvider>,
  ))
  await act(async () => await new Promise(r => setTimeout(r, 0)))
}
const box = () => host.querySelector<HTMLTextAreaElement>('[data-box]')!
const shown = () => [...host.querySelectorAll('[data-message]')].map(m => m.getAttribute('data-message'))
const all = () => [...host.querySelectorAll('button')].find(b => b.textContent!.startsWith('All'))

it('the newest word between the user and an agent alone; "All" opens the rest in place, in their order, without what the page has over it', async () => {
  got.rows = [said('q1', firefox, 'human'), said('one', user, 'agent:w'), said('two', firefox, 'human'), said('among', firefox, 'teamlead'), said('three', lead, 'human'), said('told', { kind: 'system' }, 'human')]
  await draw()
  expect(shown()).toEqual(['three'])
  expect(all()!.textContent).toBe('All 3')
  await act(async () => all()!.click())
  expect(shown()).toEqual(['one', 'two', 'three'])
  expect(all()!.getAttribute('aria-expanded')).toBe('true')
  await act(async () => all()!.click())
  expect(shown()).toEqual(['three'])
})

it('one alone has no "All"; none, only the line', async () => {
  got.rows = [said('one', user, 'agent:w')]
  await draw()
  expect([shown(), all()]).toEqual([['one'], undefined])
  got.rows = []
  await act(async () => root.render(<></>))
  await draw()
  expect([shown(), all(), box() !== null]).toEqual([[], undefined, true])
})

it('a thread longer than a read: "All" says there are more and reads them; the newest word is found however far back', async () => {
  got.before = [said('one', user, 'agent:w'), said('two', firefox, 'human')]
  got.rows = [said('three', lead, 'human'), said('four', user, 'agent:w')]
  await draw()
  expect([shown(), all()!.textContent]).toEqual([['four'], 'All 2+'])
  const line = box()
  await act(async () => all()!.click())
  await vi.waitFor(async () => {
    await act(async () => await new Promise(r => setTimeout(r, 0)))
    expect(all()!.textContent).toBe('All 4')
  }, 3000)
  expect([shown(), box() === line]).toEqual([['one', 'two', 'three', 'four'], true])
  got.rows = [said('among', firefox, 'teamlead')]
  await act(async () => root.render(<></>))
  await draw()
  expect(shown()).toEqual(['two'])
})

it.each([
  ['it waits for the user', true, [], 'Ask kite'],
  ['it does not, and an agent said something to them', false, [said('two', firefox, 'human')], 'Reply to kite'],
  ['neither', false, [said('one', user, 'agent:w'), said('among', firefox, 'teamlead')], 'Write to kite'],
] as const)('%s: the line says so, and who gets it', async (_, waits, rows, line) => {
  got.rows = [...rows]
  await draw({ waits, asker: undefined })
  expect(box().placeholder).toBe(line)
})

it("goes to the agent that asked, by its id; of a gate, or once that agent is closed, to the teamlead that is there; to the role where none is", async () => {
  const post = async (o: Partial<Props>) => {
    await act(async () => root.render(<></>))
    await draw(o)
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(box(), 'why?')
      box().dispatchEvent(new Event('input', { bubbles: true }))
    })
    const line = box().placeholder
    await act(async () => host.querySelector<HTMLButtonElement>('[data-send]')!.click())
    return [line, sent.at(-1)!.recipient, sent.at(-1)!.to]
  }
  const to = { channel: 'intent', id: 'i1', root: 'r1' }
  expect(await post({})).toEqual(['Ask firefox', 'agent:w', to])
  expect(await post({ asker: undefined })).toEqual(['Ask kite', 'agent:t', to])
  got.agents = [agent('t', 'kite', 'teamlead')]
  expect(await post({})).toEqual(['Ask kite', 'agent:t', to])
  got.agents = []
  expect(await post({})).toEqual(['Ask teamlead', undefined, to])
})

it('what was posted here stands there at once, as not delivered yet', async () => {
  got.rows = [said('two', firefox, 'human')]
  await draw()
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(box(), 'why?')
    box().dispatchEvent(new Event('input', { bubbles: true }))
  })
  await act(async () => host.querySelector<HTMLButtonElement>('[data-send]')!.click())
  expect(host.querySelectorAll('[data-message]')).toHaveLength(1)
  expect(host.querySelector('[data-message]')!.textContent).toContain('why?')
  expect(all()!.textContent).toBe('All 2')
})

it('an ended intent takes no message; what cannot be read says so, and the line is there', async () => {
  await draw({ open: false })
  expect(box()).toBeNull()
  got.fails = new Refused(500, { kind: 'broken', code: 'http.500', message: 'fault' } as never)
  await act(async () => root.render(<></>))
  await draw()
  expect([host.querySelector('[data-failed]') !== null, box() !== null]).toEqual([true, true])
})
