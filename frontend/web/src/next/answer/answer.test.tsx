// The page of one thing (page.md 5.4): what it is called, where it says it is, which buttons it has,
// and where the keyboard is. The sizes are in e2e/answer.spec.ts.
import { act, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeAll, beforeEach, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Refused } from '../api/client'
import { Live } from '../api/live'
import type { Message } from '../api/messages'
import { LiveContext } from '../api/useLive'
import type { Agent, Approval, Project, ProjectRules, Record as Card, TaskDetail, TaskRow } from '../api/wire'
import { parse } from '../app/address'
import { openMessage } from '../app/openMessage'
import { goToAnswer } from '../app/route'
import { goToNeed } from '../attention/shared'
import { Outboxes, OutboxesContext } from '../chat/outbox'
import fixtures from '../chat/cards/__fixtures__/cards.json'
import { AnswersContext, useAnswers } from '../intents/detail/answers'
import { DecisionsContext, useDecisions } from '../intents/detail/decisions'
import { GateDraftsContext } from '../intents/detail/drafts'
import { RulesContext } from '../projects/rules'
import { SharedProjects, type Projects } from '../projects/shared'
import { Answer } from './Answer'
;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const got = vi.hoisted(() => ({ m: undefined as unknown, task: undefined as unknown, rows: [] as unknown[], rules: undefined as unknown, answerRules: vi.fn() }))
vi.mock('../api/calls', async actual => ({
  ...(await actual<object>()),
  message: async () => {
    if (got.m instanceof Error) throw got.m
    return { message: got.m, names: {} }
  },
  project: async (id: string) => ({ project: { id, title: 'harbor' } as Project, repositories: [] }),
  intent: async (id: string) => ({ intent: { id, project: 'p1', no: 14, title: 'Harden the fixtures', state: 'delegated', findings: 'teamlead' }, team: { state: 'working' }, lines: [], tasks: [] }),
  liveAgents: async () => [{ id: AGENT, name: 'firefox', role: 'worker', state: 'working' } as Agent],
  closedAgents: async () => [],
  unread: async () => ({ items: [] }),
  approvalRequest: async () => new Promise(() => {}),
  task: async () => ({ intent: 'i1' }),
  tasks: async () => got.rows,
  taskWhole: async () => ({ task: got.task, names: {} }),
  rules: async () => got.rules,
  answerRules: got.answerRules,
}))

const AGENT = 'a1'
const MESSAGE: Message = { ...(fixtures.asked.open as unknown as Message), id: 'm1', project: 'p1', text: 'The port is done.', record: null, author: { kind: 'agent', agent: AGENT }, place: { channel: { kind: 'intent', id: 'i1' }, root: null } }
const carded = (record: object, o: Partial<Message> = {}): Message => ({ ...MESSAGE, record: { id: AGENT, ...record } as Card, ...o })
const question = (o: object = {}) => carded({ kind: 'question', question: { at: '2026-12-28T14:02:00.000Z', opening: 1, questions: [{ title: 'Which colour?', options: ['red', 'blue'] }], state: 'open', ...o } }, { text: 'Which colour?\n\nThe shop opens on Monday.' })
const asks = (fixtures.asks as unknown as Record<string, { card: Message }>)
const approval = (kind: string, o: Partial<Approval> = {}) => {
  const a = asks[kind]!.card.record!
  return carded({ ...a, approval: { ...a.approval!, agent: AGENT, ...o } })
}
const rule = (suggestion: string | null, text = 'English only.') => ({ items: [{ audience: 'leads', version: 1, text: 'Be short.', since: null, suggestion: suggestion && { id: suggestion, no: 2, text } }] }) as unknown as ProjectRules
const suggested = carded({ id: 'v2', kind: 'rules', rules: { audience: 'leads' } }, { text: 'Two teams asked for it.' })
const row = (id: string, o: Partial<TaskRow> = {}): TaskRow => ({ id, intent: 'i1', no: 24, line: 'l1', kind: 'gate', subkind: 'test', title: 'Try the build', state: 'waiting', agent: null, blind: false, after: [], ...o })
const gate = (o: Partial<TaskDetail> = {}) => ({ ...row('t1'), text: 'Open it on a phone.', thread_root: 'r1', made_by: AGENT, made_at: '2026-12-28T14:02:00.000Z', causes: [], evidence: [], findings: [], notes: [], answers: [], predecessor_dropped: false, reviews: null, ...o }) as unknown as TaskDetail

beforeAll(async () => void (await import('@/content/Markdown')))
let host: HTMLDivElement, root: Root, live: Live, outboxes: Outboxes
const openRules = vi.fn()
const two = { data: { items: [{}, {}] }, error: undefined, retry: () => {} } as unknown as Projects
beforeEach(() => {
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  live = new Live({ hidden: () => false }, () => 0)
  outboxes = new Outboxes()
  got.rows = [row('t1'), row('t2', { state: 'todo', after: ['t1'] }), row('t3', { state: 'todo', after: ['t1'] })]
  got.answerRules.mockReset().mockResolvedValue({})
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})
/** What the page holds for its gates. */
function Held({ children }: { children: ReactNode }) {
  const answers = useAnswers()
  return <AnswersContext.Provider value={answers}><GateDraftsContext.Provider value={answers.drafts}><DecisionsContext.Provider value={useDecisions()}>{children}</DecisionsContext.Provider></GateDraftsContext.Provider></AnswersContext.Provider>
}
async function open(url: string) {
  window.history.replaceState(null, '', url)
  const { pathname, search, hash } = window.location
  await act(async () => root.render(
    <TooltipProvider>
      <LiveContext.Provider value={live}>
        <SharedProjects.Provider value={two}><OutboxesContext.Provider value={outboxes}><RulesContext.Provider value={{ open: openRules } as never}><Held><Answer key={url} address={parse(pathname, search, hash) as never} /></Held></RulesContext.Provider></OutboxesContext.Provider></SharedProjects.Provider>
      </LiveContext.Provider>
    </TooltipProvider>,
  ))
  await act(async () => await new Promise(r => setTimeout(r, 0)))
}
const again = () => act(async () => {
  live.notice({ kinds: ['chat', 'work', 'projects'] } as never)
  await new Promise(r => setTimeout(r, 250))
})
const M1 = '/p/p1/i/i1?view=answer&message=m1'
const head = () => host.querySelector('h1')!
const block = (name: string) => [...host.querySelectorAll('section')].find(s => s.querySelector('h2')!.textContent === name)
const buttons = (of: Element | undefined) => [...of!.querySelectorAll('button')].map(b => b.textContent)
const button = (of: Element | undefined, name: string) => [...of!.querySelectorAll('button')].find(b => b.textContent === name)!

it.each([
  ['a question', question(), 'Question: Which colour?, harbor, i14'],
  ['an approval', approval('command'), 'Approval: firefox asks to run a command, harbor, i14'],
  ['a form', approval('question'), 'Approval: firefox asks 1 question, harbor, i14'],
  ['a kind that is not known', approval('command', { kind: 'nobody_knows' as never, options: undefined }), 'Approval: firefox nobody_knows, harbor, i14'],
  ['a suggested change of the rules', suggested, 'Rules: Change the rules for running the work, harbor, i14'],
  ['a report', { ...MESSAGE, text: 'The **port** is done. Nothing is left.' }, 'Message: The port is done., harbor, i14'],
  ['a delivery that failed', carded({ id: 'm0', kind: 'delivery_failed', failed: { card: null, said: { agent: AGENT, kind: 'message', word: 'did_not_take_effect', reason: 'refused', since: null, beside: null, take_back: null } } }, { text: 'Your message m0 did not take effect.', author: { kind: 'system' } }), 'Message: A message did not get through to firefox, harbor, i14'],
])('%s: what it is, its title and where it is stand in its heading, which has the keyboard', async (_, m, says) => {
  got.m = m
  got.rules = rule('v2')
  await open(M1)
  expect(head().textContent).toBe(says)
  expect(document.activeElement).toBe(head())
})

it('a question has its background in the one and its form in the other; answered, no form', async () => {
  got.m = question()
  await open(M1)
  expect(block('Input')!.textContent).toContain('The shop opens on Monday.')
  expect(block('Input')!.textContent).toContain('firefox worker')
  // The title stands over the page: not a second time over the form.
  expect(block('Output')!.textContent).not.toContain('Which colour?')
  expect(block('Output')!.querySelectorAll('[role=radio], [type=radio]')).toHaveLength(3)
  got.m = question({ state: 'settled' })
  await again()
  expect(block('Output')!.querySelector('[data-ended]')!.textContent).toBe('Settled by firefox worker')
  expect(buttons(block('Output'))).not.toContain('Answer')
})

it('where it is is read: an address of another intent is put right, with the thread it is in, and the conversation left where it went', async () => {
  got.m = { ...question(), place: { channel: { kind: 'intent', id: 'i1' }, root: 'r1' } }
  const entries = window.history.length
  await open('/p/p9/i/i9?view=answer&message=m1&right=needs')
  const at = () => window.location.pathname + window.location.search + window.location.hash
  expect(at()).toBe('/p/p1/i/i1?view=answer&message=m1&thread=r1&right=needs#m-m1')
  await open('/p/p1/i/i1?view=answer&message=m1&thread=r5#m-m9')
  expect(at()).toBe('/p/p1/i/i1?view=answer&message=m1&thread=r5#m-m9')
  expect(window.history.length).toBe(entries)
})

it('led to again, its heading has the keyboard again', async () => {
  got.m = question()
  await open(M1)
  act(() => head().blur())
  await act(async () => goToAnswer({ project: 'p1', intent: 'i1', card: 'm1' }))
  expect(document.activeElement).toBe(head())
})

it('led to by a notification, its heading has the keyboard without a ring, whatever was typed last; by the page or the way back, as the browser draws it', async () => {
  const focus = vi.spyOn(HTMLElement.prototype, 'focus')
  const quiet = { preventScroll: true, focusVisible: false }, drawn = { preventScroll: true }
  const last = () => focus.mock.lastCall![0]
  got.m = question()
  got.task = gate()
  await openMessage('m1', undefined, true)
  await open(M1)
  expect(last()).toEqual(quiet)
  act(() => goToAnswer({ project: 'p1', intent: 'i1', card: 'm1' }))
  expect(last()).toEqual(drawn)
  await open(GATE)
  const waits = { kind: 'gate', gate: { project: 'p1', intent: 'i1', task: 't1', card: 'c1' } } as never
  act(() => goToNeed(waits))
  expect(last()).toEqual(quiet)
  act(() => goToNeed(waits, 'needs'))
  expect(last()).toEqual(drawn)
  act(() => goToNeed(waits))
  act(() => void window.dispatchEvent(new PopStateEvent('popstate')))
  await open(M1)
  expect(last()).toEqual(drawn)
})

it('a change of the rules is accepted once, by its own id; edited, in the rules window', async () => {
  got.m = suggested
  got.rules = rule('v2')
  await open(M1)
  expect([...block('Input')!.querySelectorAll('[data-line]')].map(l => l.textContent)).toEqual(['-Be short.', '+English only.'])
  await act(async () => button(block('Output'), 'Edit').click())
  expect(openRules).toHaveBeenCalledWith('p1', 'leads')
  await act(async () => button(block('Output'), 'Accept').click())
  expect(got.answerRules.mock.calls).toEqual([['v2', true]])
  // Until it is read that it waits no more, a second press answers nothing.
  expect(button(block('Output'), 'Accept').disabled).toBe(true)
  expect(button(block('Output'), 'Decline').disabled).toBe(true)
})

it.each([['another took its place', rule('v3', 'Theirs.')], ['it was answered', rule(null)]])('a change of the rules while its page is open, %s: its message, and no button', async (_, now) => {
  got.m = suggested
  got.rules = rule('v2')
  await open(M1)
  got.rules = now
  await again()
  expect(block('Input')!.textContent).toContain('Two teams asked for it.')
  expect(block('Input')!.querySelector('[data-line]')).toBeNull()
  expect(block('Output')!.textContent).toBe('Outputno longer waits')
  expect(buttons(block('Output'))).toEqual([])
})

const GATE = '/p/p1/i/i1?view=answer&task=t1'
it('a gate: its kind, its title, its text whole, how many wait for it, and "Add to what it asks", whose line stays when the gate is over', async () => {
  got.task = gate()
  await open(GATE)
  expect(head().textContent).toBe('Manual test: Try the build, harbor, i14#24')
  expect(document.activeElement).toBe(head())
  expect(host.querySelector('[data-back-to]')!.textContent).toBe('harbor i14#24 Harden the fixtures')
  expect(block('Input')!.textContent).toContain('Open it on a phone.')
  expect(block('Output')!.textContent).toContain('2 tasks wait for this')
  const foot = () => host.querySelector('[data-foot]')
  expect(block('Input')!.lastElementChild).toBe(foot())
  expect(foot()!.textContent).toContain('Add to what it asks')
  got.task = gate({ state: 'answered', result: 'passed' } as never)
  got.rows = [row('t1', { state: 'answered' })]
  await again()
  expect(foot()!.querySelector<HTMLButtonElement>('[data-add]')).toMatchObject({ disabled: true, className: expect.stringContaining('hidden') })
  expect(block('Output')!.textContent).not.toContain('wait for this')
  await open(`${GATE}#m-m9`)
  expect(foot()).toBeNull()
})

it('a task that is no gate, or a message that is not there, has no page', async () => {
  got.task = { ...gate(), kind: 'implement' }
  await open(GATE)
  expect(host.textContent).toContain('not here')
  expect(host.querySelector('h1')).toBeNull()
  got.m = new Refused(404, { kind: 'missing', code: 'chat.message', message: 'no such message' } as never)
  await open(M1)
  expect(host.textContent).toContain('not here')
})
