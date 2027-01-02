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
import { answerOf, parse, type Address } from '../app/address'
import { openMessage } from '../app/openMessage'
import { OrderContext, useOrder } from '../app/order'
import { goToAnswer } from '../app/route'
import { goToNeed, SharedNeeds, type AllNeeds } from '../attention/shared'
import { Outboxes, OutboxesContext } from '../chat/outbox'
import fixtures from '../chat/cards/__fixtures__/cards.json'
import { AnswersContext, useAnswers } from '../intents/detail/answers'
import { DecisionsContext, useDecisions } from '../intents/detail/decisions'
import { GateDraftsContext } from '../intents/detail/drafts'
import { RulesContext } from '../projects/rules'
import { SharedProjects, type Projects } from '../projects/shared'
import { Answer } from './Answer'
;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const got = vi.hoisted(() => ({ m: undefined as unknown, task: undefined as unknown, rows: [] as unknown[], rules: undefined as unknown, answerRules: vi.fn(), chat: [] as unknown[], intent: 'delegated' }))
vi.mock('../api/calls', async actual => ({
  ...(await actual<object>()),
  message: async () => {
    if (got.m instanceof Error) throw got.m
    return { message: got.m, names: {} }
  },
  project: async (id: string) => ({ project: { id, title: 'harbor' } as Project, repositories: [] }),
  intent: async (id: string) => ({ intent: { id, project: 'p1', no: 14, title: 'Harden the fixtures', state: got.intent, findings: 'teamlead' }, team: { state: 'working' }, lines: [], tasks: [] }),
  liveAgents: async () => [{ id: AGENT, name: 'firefox', role: 'worker', state: 'working' } as Agent],
  closedAgents: async () => [],
  unread: async () => ({ items: [] }),
  chat: async (place: { root?: string }) => ({ messages: place.root === undefined ? [] : got.chat, upto: '9' }),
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
  outboxes = new Outboxes(() => new Promise(() => {}))
  waits = undefined
  got.chat = []
  got.intent = 'delegated'
  got.rows = [row('t1'), row('t2', { state: 'todo', after: ['t1'] }), row('t3', { state: 'todo', after: ['t1'] })]
  got.answerRules.mockReset().mockResolvedValue({})
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})
/** What waits for the user, as the page last read it. */
let waits: AllNeeds | undefined
const since = '2026-12-28T14:02:00.000Z'
const needs = (o: object) => ({ project_titles: { p1: 'harbor' }, names: {}, approvals: [], gates: [], questions: [], rules: [], stopped: [], leads: [], managers: [], findings: [], sign_in: [], quota: [], cut_off: [], messages: [], ...o }) as unknown as AllNeeds
const gateWaits = (task: string, title: string) => ({ task, title, name: 'i14#24', subkind: 'test', project: 'p1', intent: 'i1', card: `of-${task}`, line: { title: 'Harden the fixtures' }, since })
const asksToo = { message: 'm1', project: 'p1', intent: { id: 'i1', title: 'Harden the fixtures' }, agent_name: 'firefox', role: 'worker', title: 'Which colour?', more: 0, since }
/** What the page holds for its gates, and the order of what waits. */
function Held({ of, children }: { of?: string; children: ReactNode }) {
  const answers = useAnswers()
  const order = useOrder(waits, answers, of)
  return <SharedNeeds.Provider value={{ data: waits, error: undefined, retry: () => {} }}><OrderContext.Provider value={order}><AnswersContext.Provider value={answers}><GateDraftsContext.Provider value={answers.drafts}><DecisionsContext.Provider value={useDecisions()}>{children}</DecisionsContext.Provider></GateDraftsContext.Provider></AnswersContext.Provider></OrderContext.Provider></SharedNeeds.Provider>
}
const draw = (address: Address, key?: string) => root.render(
  <TooltipProvider>
    <LiveContext.Provider value={live}>
      <SharedProjects.Provider value={two}><OutboxesContext.Provider value={outboxes}><RulesContext.Provider value={{ open: openRules } as never}><Held of={answerOf(address)}><Answer key={key ?? answerOf(address)} address={address as never} /></Held></RulesContext.Provider></OutboxesContext.Provider></SharedProjects.Provider>
    </LiveContext.Provider>
  </TooltipProvider>,
)
const here = () => parse(window.location.pathname, window.location.search, window.location.hash)
async function open(url: string) {
  window.history.replaceState(null, '', url)
  await act(async () => draw(here(), url))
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

const nextOne = () => host.querySelector<HTMLButtonElement>('[data-next]')
const press = (b: HTMLElement) => act(async () => { b.focus(); b.click() })
const pick = (words: string) => press([...host.querySelectorAll<HTMLElement>('[role=radio], [type=radio]')].find(r => r.closest('label')!.textContent!.startsWith(words))!)
const answerIt = () => press([...block('Output')!.querySelectorAll('button')].find(b => b.textContent!.startsWith('Answer'))!)

it('answered here, "Next to answer" stands at the foot of the Output with the keyboard, by the title of what it leads to; taken back, it goes and the form is as it was', async () => {
  got.task = gate()
  waits = needs({ gates: [gateWaits('t1', 'Try the build')], questions: [asksToo] })
  await open(`${GATE}&right=needs`)
  expect(nextOne()).toBeNull()
  await pick('OK')
  await answerIt()
  expect(nextOne()!.textContent).toBe('Next to answer: firefox worker asks Which colour?')
  expect(document.activeElement).toBe(nextOne())
  expect(block('Output')!.contains(nextOne())).toBe(true)
  // The key that answered, held down still, leads nowhere; nor does the second click of a double one.
  const held = new KeyboardEvent('keydown', { key: 'Enter', repeat: true, bubbles: true, cancelable: true })
  act(() => void nextOne()!.dispatchEvent(held))
  act(() => void nextOne()!.dispatchEvent(new MouseEvent('click', { detail: 2, bubbles: true })))
  expect([held.defaultPrevented, window.location.search]).toEqual([true, '?view=answer&task=t1&right=needs'])
  await press(button(block('Output'), 'Undo'))
  expect(nextOne()).toBeNull()
  expect(host.querySelector('[aria-checked=true]')!.closest('label')!.textContent).toBe('OK')
  expect(block('Output')!.contains(document.activeElement)).toBe(true)
  await answerIt()
  act(() => nextOne()!.click())
  // What was in front on the right stays there.
  expect(window.location.pathname + window.location.search + window.location.hash).toBe('/p/p1/i/i1?view=answer&message=m1&right=needs#m-m1')
})

it('settled already as it is opened, or settled while it is open: "Next" is there, and the keyboard stays where it is', async () => {
  got.task = gate({ state: 'answered', result: 'passed' } as never)
  waits = needs({ questions: [asksToo] })
  await open(GATE)
  expect(nextOne()).not.toBeNull()
  expect(document.activeElement).toBe(head())
  got.task = gate()
  waits = needs({ gates: [gateWaits('t1', 'Try the build')], questions: [asksToo] })
  await open(`${GATE}#m-m9`)
  const field = document.createElement('textarea')
  document.body.append(field)
  field.focus()
  waits = needs({ questions: [asksToo] })
  await act(async () => draw(here(), `${GATE}#m-m9`))
  expect(nextOne()).not.toBeNull()
  expect(document.activeElement).toBe(field)
  field.remove()
})

it('only things to read are left: "Next to read", from a report too; nothing left, no button', async () => {
  const two = [{ ...MESSAGE, text: 'The port is done.', created_at: since, pos: 1 }, { ...MESSAGE, id: 'm2', text: 'The docs are done.', created_at: since, pos: 2 }]
  got.task = gate({ state: 'answered', result: 'passed' } as never)
  waits = needs({ messages: two })
  await open(GATE)
  expect(nextOne()!.textContent).toBe('Next to read: The port is done.')
  got.m = two[0]
  await open(M1)
  expect(nextOne()!.textContent).toBe('Next to read: The docs are done.')
  waits = needs({ messages: two.slice(0, 1) })
  await act(async () => draw(here(), M1))
  expect(nextOne()).toBeNull()
})

it.each([
  ['a question', () => (got.m = question()), { questions: [asksToo] }, async () => { await pick('red'); await answerIt() }],
  ['a change of the rules', () => { got.m = suggested; got.rules = rule('v2') }, { rules: [{ message: 'm1', project: 'p1', audience: 'leads', since }] }, () => press(button(block('Output'), 'Accept'))],
])('%s answered here: "Next" is there at once; while it is read, and as long as it waits, it is not', async (_, comes, its, answer) => {
  waits = needs({ ...its, gates: [gateWaits('t9', 'Another build')] })
  comes()
  const seen: (string | null)[] = []
  const watch = new MutationObserver(() => seen.push(nextOne()?.textContent ?? null))
  watch.observe(host, { childList: true, subtree: true })
  await open(M1)
  watch.disconnect()
  expect(seen.filter(Boolean)).toEqual([])
  await answer()
  expect(nextOne()!.textContent).toBe('Next to answer: i14#24 Manual test Another build')
  expect(document.activeElement).toBe(nextOne())
})

// The box of the Talk: what is said there, and to whom. What the Talk itself does: talk.test.tsx.
const line = () => host.querySelector<HTMLTextAreaElement>('[data-talk] [data-box]')?.placeholder
const answer = { ...MESSAGE, id: 'm2', text: 'red', author: { kind: 'user' }, recipient: `agent:${AGENT}`, kind: 'text' } as Message
it.each([
  ['a question', question(), 'Ask firefox'],
  ['one that is answered', question({ state: 'answered', answer }), 'Reply to firefox'],
  ['an approval', approval('command'), 'Ask firefox'],
  ['a suggested change of the rules', suggested, 'Ask firefox'],
  ['a report', { ...MESSAGE, text: 'The port is done.' }, 'Reply to firefox'],
  ['a word of workriver', carded({ id: 'm0', kind: 'delivery_failed', failed: { card: null, said: { agent: AGENT, kind: 'message', word: 'did_not_take_effect', reason: 'refused', since: null, beside: null, take_back: null } } }, { author: { kind: 'system' } }), 'Write to teamlead'],
])('the Talk of %s', async (_, m, says) => {
  got.m = m
  got.rules = rule('v2')
  // The page shows both over it.
  got.chat = [m, answer]
  await open(M1)
  expect(line()).toBe(says)
  expect(host.querySelectorAll('[data-talk] [data-message="m1"]')).toHaveLength(0)
  expect(host.querySelectorAll('[data-talk] [data-message="m2"]')).toHaveLength(says === 'Reply to firefox' && (m as Message).record !== null ? 0 : 1)
})

it("the Talk of a gate is its thread's, with its teamlead; one of an ended intent has no line", async () => {
  got.task = gate()
  got.chat = [{ ...answer, text: 'Why now?' }]
  await open('/p/p1/i/i1?view=answer&task=t1')
  expect(line()).toBe('Ask teamlead')
  expect(block('Talk')!.textContent).toContain('Why now?')
  got.task = gate({ state: 'answered', result: { kind: 'accept', note: '' } as never })
  await again()
  expect(line()).toBe('Write to teamlead')
  got.intent = 'abandoned'
  await open(M1.replace('m1', 'm9'))
  await open('/p/p1/i/i1?view=answer&task=t1')
  expect([block('Talk') !== undefined, line()]).toEqual([true, undefined])
})
