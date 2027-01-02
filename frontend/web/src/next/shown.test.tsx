// Another's text is drawn through visible() (page.md 5.3, security.md "Shown as text"), held
// where it is drawn: inside the shared components most places draw through, then at each
// place that draws a name or a title itself. A right-to-left override (U+202E) in a name is
// drawn as its code point, never obeyed; so is what nobody sees, also in the words on hover, in
// the name for a screen reader and in the name a file is saved under.
import { readdirSync, readFileSync } from 'node:fs'
import { join, relative } from 'node:path'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { ReactFlowProvider } from '@xyflow/react'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { ChipName, Content } from '@/content/Chips'
import { visible } from '@/content/visible'
import { Who } from '@/agents/Mark'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Tip } from '@/ui/Tip'
import { Refused } from './api/client'
import { Live } from './api/live'
import type { Message } from './api/messages'
import { LiveContext } from './api/useLive'
import type { Agent, Line, QuestionCard, TaskRow } from './api/wire'
import { details, FailedRead, RefusalLine } from './app/frames'
import { Answer } from './answer/Answer'
import { Files } from './attachments/Files'
import { OrderContext, useOrder } from './app/order'
import { Needs } from './attention/Needs'
import { SharedNeeds, type AllNeeds } from './attention/shared'
import { AgentName } from './chat/cards/Records'
import asks from './chat/cards/__fixtures__/cards.json'
import { MessageRow } from './chat/Message'
import { Opened, OpenedContext } from './chat/opened'
import { Outboxes, OutboxesContext } from './chat/outbox'
import { Chip, RefsContext } from './chat/refs'
import type { Commits } from './intents/commits'
import { AnswersContext, useAnswers } from './intents/detail/answers'
import { DecisionsContext, useDecisions } from './intents/detail/decisions'
import { GateDraftsContext } from './intents/detail/drafts'
import { HeldAnswers } from './intents/detail/Held'
import { LoosePanel } from './intents/detail/Loose'
import { TaskNode } from './intents/Flow'
import type { NodeFacts } from './intents/graph'
import { LineKey } from './intents/LineKey'
import { ActDialog, Choice } from './projects/forms'
import { SharedProjects, type Projects } from './projects/shared'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

// The reads a place here makes by itself: the repositories of the project, for the key of its lines; what the page of one thing is of.
const got = vi.hoisted(() => ({ message: undefined as unknown, said: undefined as unknown, task: undefined as unknown, title: '', agent: {} as unknown }))
vi.mock('./api/calls', async actual => ({
  ...(await actual<object>()),
  project: async () => ({ project: { id: 'p', title: got.title }, repositories: [] }),
  intent: async () => ({ intent: { id: 'i', project: 'p', no: 14, title: got.title, state: 'delegated', findings: 'teamlead' }, team: { state: 'working' }, lines: [], tasks: [] }),
  message: async () => ({ message: got.message, names: {} }),
  chat: async () => ({ messages: [got.said], upto: '9' }),
  task: async () => got.task,
  tasks: async () => [got.task],
  taskWhole: async () => ({ task: got.task, names: {} }),
  rules: async () => ({ items: [{ audience: 'leads', version: 1, text: got.title, since: null, suggestion: { id: 'v2', no: 2, text: `${got.title}.` } }] }),
  liveAgents: async () => [got.agent],
  closedAgents: async () => [],
  unread: async () => ({ items: [] }),
  approvalRequest: async () => new Promise(() => {}),
}))

const RLO = '‮'
const SHOWN = '⟨U+202E⟩'

let host: HTMLDivElement, root: Root
beforeEach(() => {
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
  document.body.innerHTML = ''
})
const draw = async (node: React.ReactNode) => {
  await act(async () => root.render(<TooltipProvider delayDuration={0}>{node}</TooltipProvider>))
  await act(async () => {})
}
/** All the page shows now, portals included, with the override nowhere in it. */
const page = () => {
  const all = document.body.textContent!
  expect(all).not.toContain(RLO)
  return all
}

describe('the shared components draw a name visible', () => {
  it('Content', async () => {
    await draw(<Content text={`plan ${RLO}b`} />)
    expect(page()).toBe(`plan ${SHOWN}b`)
  })

  it('ChipName, short and shortened (what is shown, what is read out)', async () => {
    await draw(
      <>
        <ChipName name={`a${RLO}fdp.command`} />
        <ChipName name={`report-of-the-week-long-name${RLO}fdp.command`} />
      </>,
    )
    const [short, long] = [...host.querySelectorAll('.chip-name')]
    expect(short.textContent).toBe(`a${SHOWN}fdp.command`)
    expect(long.querySelector('.sr-only')!.textContent).toBe(`report-of-the-week-long-name${SHOWN}fdp.command`)
    expect(long.querySelector('[aria-hidden]')!.textContent).toContain('fdp.command')
    page()
  })

  it('Tip, given a string', async () => {
    await draw(
      <Tip text={`by ${RLO}worker`}>
        <button type="button">x</button>
      </Tip>,
    )
    await act(async () => host.querySelector('button')!.focus())
    expect(document.querySelector('[role="tooltip"]')!.textContent).toBe(`by ${SHOWN}worker`)
    page()
  })

  it("Who: an agent's mark, its initials: a mark of the name is whole, never its bracket alone", async () => {
    await draw(<><Who name={`${RLO}worker-3`} /><Who name={`${RLO}ab cd`} /></>)
    expect([...host.querySelectorAll('.who')].map(w => w.textContent)).toEqual([`${SHOWN}3`, `${SHOWN}C`])
    page()
  })

  it('ChipName: shortened in the middle, a mark at either end of the cut is whole or left out', async () => {
    const atHead = `${'a'.repeat(15)}${RLO}${'b'.repeat(20)}.md`
    const atTail = `${'a'.repeat(30)}${RLO}bbbb.md`
    await draw(<><ChipName name={atHead} /><ChipName name={atTail} /></>)
    const shown = [...host.querySelectorAll('.chip-name [aria-hidden]')].map(s => s.textContent)
    expect(shown).toEqual([`${'a'.repeat(15)}…bbbbbbb.md`, `${'a'.repeat(22)}…bbbb.md`])
    // The whole name, visible, is still read out.
    expect([...host.querySelectorAll('.chip-name .sr-only')].map(s => s.textContent)).toEqual([visible(atHead), visible(atTail)])
    page()
  })

  it("ActDialog's title and question, Choice's options", async () => {
    await draw(
      <ActDialog open onOpenChange={() => {}} title={`Remove ${RLO}repo`} ask={`Remove ${RLO}repo?`} submit="Remove" onSubmit={async () => {}}>
        <Choice label="Machine" value="m1" onChange={() => {}} options={[{ value: 'm1', label: `box ${RLO}one` }]} />
      </ActDialog>,
    )
    const all = page()
    expect(all).toContain(`Remove ${SHOWN}repo`)
    expect(all).toContain(`Remove ${SHOWN}repo?`)
    expect(all).toContain(`box ${SHOWN}one`)
  })

  it("AgentName: an agent by its name in a conversation (an approval card's head)", async () => {
    const agents = new Map([['a1', { id: 'a1', name: `worker-${RLO}3` } as Agent]])
    await draw(
      <RefsContext.Provider value={{ project: 'p', names: {}, agents }}>
        <AgentName id="a1" />
      </RefsContext.Provider>,
    )
    expect(page()).toBe(`worker-${SHOWN}3`)
  })
})

describe('each place by itself', () => {
  /** One text with a sign that turns what follows and one that nobody sees. */
  const X = `a${RLO}b\u200bc`
  const M = visible(X)
  beforeAll(async () => {
    await import('@/content/Markdown')
  })
  /** All that is read, hovered or read out now. */
  const said = () => [document.body.textContent!, ...[...document.querySelectorAll('*')].flatMap(e => ['title', 'aria-label', 'alt', 'placeholder'].map(a => e.getAttribute(a) ?? ''))].join('\n')
  const marked = (times = 1) => {
    expect(said()).not.toMatch(/[\u202e\u200b]/)
    expect(document.body.textContent!.split(M).length - 1).toBeGreaterThanOrEqual(times)
  }
  const within = (node: React.ReactNode) => draw(
    <LiveContext.Provider value={new Live({ hidden: () => false }, () => 0)}>
      <RefsContext.Provider value={{ project: 'p', names: {}, agents: new Map([[by, { id: by, name: X, role: 'worker', state: 'working' } as Agent]]) }}>
        <OpenedContext.Provider value={new Opened()}>
          <OutboxesContext.Provider value={new Outboxes()}>{node}</OutboxesContext.Provider>
        </OpenedContext.Provider>
      </RefsContext.Provider>
    </LiveContext.Provider>,
  )
  /** What waits, and the order of it, as the page holds them; the page that is open waits no more. */
  function Waiting({ n, children }: { n: object; children: React.ReactNode }) {
    const none = { project_titles: { p: X }, gates: [], approvals: [], questions: [], rules: [], stopped: [], leads: [], managers: [], findings: [], sign_in: [], quota: [], cut_off: [], messages: [], names: {} }
    const needs = { ...none, ...n } as unknown as AllNeeds
    const order = useOrder(needs, { sent: {}, drafts: new Map() }, 'settled')
    return <SharedNeeds.Provider value={{ data: needs, error: undefined, retry: () => {} }}><OrderContext.Provider value={order}>{children}</OrderContext.Provider></SharedNeeds.Provider>
  }
  const { open, answered } = (asks as unknown as { asked: Record<'open' | 'answered', Message> }).asked
  const by = (open.author as { agent: string }).agent

  it.each(['quiet', 'loose'] as const)("a commit's node, %s: its subject and its branch", async look => {
    const facts: NodeFacts = { name: '01234567', title: X, kind: 'implement', untested: false, look, waits: false, branch: X, agent: null, blind: false, picked: false, mark: null }
    await within(<ReactFlowProvider><TaskNode {...({ id: 'c', data: facts } as Parameters<typeof TaskNode>[0])} /></ReactFlowProvider>)
    marked(2)
  })

  const line = { id: 'l1', branch: X, title: X, state: 'open', repository: 'r' } as unknown as Line
  const task = { id: 't1', intent: 'i', no: 1, line: 'l1', kind: 'implement', title: X, state: 'delivered', agent: null, blind: false, after: [] } as TaskRow
  const commit = { hash: '0123456789abcdef', subject: X, task: null, changed: { files: 1, add: 1, del: 0, merge: false } }
  it.each([['the task it belongs to', { ...task, linked: [commit.hash] }], ['the tasks to choose from', task]])("a commit's panel: its subject, its branch, and %s", async (_, row) => {
    await within(<LoosePanel address={{ kind: 'intent', project: 'p', intent: 'i' }} hash={commit.hash} intentNo={1} lines={[line]} rows={[row]} commits={new Map([['l1', { items: [commit], more: false }]]) as unknown as Commits} narrow={false} />)
    const choice = host.querySelector<HTMLElement>('[role="combobox"]')
    await act(async () => choice?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })))
    marked(2)
  })

  it("a line's branch in the key, and on hover; in the key folded", async () => {
    await within(<LineKey project="p" lines={[line]} requests={[]} picked="l1" pick={() => {}} ends />)
    marked(2)
    localStorage.setItem('workriver.next.line-key-folded', '1')
    await within(<LineKey key="folded" project="p" lines={[line]} requests={[]} picked="l1" pick={() => {}} ends />)
    localStorage.clear()
    expect(host.querySelector('[data-folded]')!.textContent).toContain(M)
    marked()
  })

  it("the words of a tip: a reference's whole title", async () => {
    await within(<Chip id="t1" n={{ kind: 'task', name: 'i1#1', title: X, project: 'p', intent: 'i' } as never} />)
    await act(async () => host.querySelector('button')!.focus())
    expect(document.querySelector('[role="tooltip"]')!.textContent).toContain(M)
    marked()
  })

  it('a file saved from its chip and from its window: the name it is saved under', async () => {
    const saved: string[] = []
    vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) { saved.push(this.download) })
    URL.createObjectURL = () => 'blob:x'
    URL.revokeObjectURL = () => {}
    const list = [{ id: 'one', name: `${X}.bin`, mime: 'application/octet-stream', size: 1, file: new File(['x'], 'x') }, { id: 'two', name: `${X}.txt`, mime: 'text/plain', size: 1, file: new File(['x'], 'x') }]
    await within(<Files list={[...list, { id: 'three', name: `${X}.png`, mime: 'image/png', size: 1, file: new File(['x'], 'x') }]} />)
    expect(host.querySelector('[data-file="three"]')!.getAttribute('aria-label')).toContain(M)
    await act(async () => host.querySelector<HTMLButtonElement>('[data-file="one"]')!.click())
    await act(async () => host.querySelector<HTMLButtonElement>('[data-file="two"]')!.click())
    await act(async () => document.querySelector<HTMLButtonElement>('[data-viewer] [aria-label="Download"]')!.click())
    await vi.waitFor(() => expect(saved).toEqual([`${M}.bin`, `${M}.txt`]))
    marked(2)
    vi.restoreAllMocks()
  })

  it('a question: its title, its background and its options, asked, answered, over, and settled by whom', async () => {
    const q = (m: Message, o: Partial<QuestionCard> = {}): Message => ({ ...m, text: `${X}\n\n${X}`, record: { ...m.record!, question: { ...m.record!.question!, questions: [{ title: X, options: [X, 'b'] }, { title: X, options: [X, 'b'] }], ...o } } })
    await within(<MessageRow m={q(open)} at={false} />)
    marked(4)
    await within(<MessageRow key="answered" m={q(answered)} at={false} />)
    await act(async () => [...host.querySelectorAll('button')].find(b => b.textContent === 'see the choices')!.click())
    marked(4)
    await within(<MessageRow key="over" m={q(open, { state: 'over' })} at={false} />)
    marked(4)
    await within(<MessageRow key="settled" m={q(open, { state: 'settled', questions: [{ title: X }] })} at={false} />)
    await vi.waitFor(() => expect(host.querySelector('[data-background]')!.textContent).toContain(M))
    expect(host.querySelector('[data-ended]')!.textContent).toBe(`Settled by ${M} worker`)
    marked(4)
  })

  it('the page of one thing: its project, its intent, its title, who asks, and what, of each kind; and what is next, who asks it and what', async () => {
    const next = { questions: [{ message: 'm9', project: 'p', agent_name: X, role: 'worker', intent: null, title: X, more: 0, since: open.created_at }] }
    Object.assign(got, { title: X, agent: { id: by, name: X, role: 'worker', state: 'working' } })
    const Held = ({ children }: { children: React.ReactNode }) => {
      const answers = useAnswers()
      return <SharedProjects.Provider value={{ data: { items: [{}, {}] } } as unknown as Projects}><Waiting n={next}><AnswersContext.Provider value={answers}><GateDraftsContext.Provider value={answers.drafts}><DecisionsContext.Provider value={useDecisions()}>{children}</DecisionsContext.Provider></GateDraftsContext.Provider></AnswersContext.Provider></Waiting></SharedProjects.Provider>
    }
    // What the Talk says: who wrote it, and the words; its line names who gets it.
    got.said = { ...open, id: 's', kind: 'text', text: X, record: null, recipient: 'human' }
    const line = () => expect(host.querySelector<HTMLTextAreaElement>('[data-talk] textarea')!.placeholder).toContain(SHOWN)
    const at = { kind: 'intent', project: 'p', intent: 'i', view: 'answer' } as const
    const m: Message = { ...open, id: 'm', project: 'p', text: X, record: null, place: { channel: { kind: 'intent', id: 'i' }, root: null } }
    const record = (r: object) => ({ ...m, record: { id: by, ...r } }) as Message
    const asked = (kind: 'command' | 'question') => {
      const { approval } = (asks.asks[kind].card as unknown as Message).record!
      return record({ kind: 'approval', approval: { ...approval!, agent: by, summary: X, why: X } })
    }
    for (const [kind, of, times] of [
      ['Question', { ...record({ kind: 'question', question: { ...open.record!.question!, questions: [{ title: X, options: [X, 'b'] }] } }), text: `${X}\n\n${X}` }, 11],
      // The command itself is drawn in the stricter form (`visibleStrict`).
      ['Approval', asked('command'), 10],
      ['Approval', asked('question'), 10],
      ['Rules', record({ id: 'v2', kind: 'rules', rules: { audience: 'leads' } }), 11],
      ['Message', m, 10],
    ] as [string, Message, number][]) {
      got.message = of
      await within(<Held><Answer key={kind + times} address={{ ...at, of: 'm' }} /></Held>)
      await vi.waitFor(() => marked(times))
      expect(host.querySelector('h1')!.textContent).toMatch(new RegExp(`^${kind}: `))
      line()
    }
    got.task = { id: 't', intent: 'i', no: 1, line: 'l', kind: 'gate', subkind: 'decide', choice: true, title: X, state: 'waiting', agent: null, after: [], text: X, options: [{ id: 'a', label: X }], thread_root: 'r', made_by: by, made_at: open.created_at, causes: [], evidence: [], findings: [], notes: [], answers: [] }
    await within(<Held><Answer key="gate" address={{ ...at, task: 't' }} /></Held>)
    await vi.waitFor(() => marked(11))
    expect(host.querySelector('h1')!.textContent).toMatch(/^Decision: /)
    got.title = ''
  })

  it('what a box is for and who gets it, and an answer that is held: its title and its words', async () => {
    got.said = { ...open, id: 's', kind: 'text', text: 'b', record: null, recipient: 'human' }
    const agents = { byId: new Map(), error: undefined, retry: () => {} }
    const { Conversation } = await import('./chat/Thread')
    await within(<Waiting n={{}}><Conversation of={{ project: 'p', intent: 'i', root: 'r' }} about={X} talk={{ agents, outboxes: new Outboxes(), open: true, ready: true }} /></Waiting>)
    expect(host.querySelector('[data-about]')!.textContent).toBe(M)
    await within(<AnswersContext.Provider value={{ sent: { t: { title: X, words: X, note: X, delivery: { step: 'pending' } } } } as never}><HeldAnswers open={undefined} /></AnswersContext.Provider>)
    marked(3)
  })

  it('"needs you": who asks and what, the intent, the project, a command’s beginning', async () => {
    const at = { project: 'p', since: '2027-01-01T00:00:00Z', task: null, agent: by, agent_name: X }
    const waits = {
      questions: [{ ...at, message: 'm1', role: 'worker', intent: { id: 'i', title: X }, title: X, more: 0 }],
      rules: [{ ...at, id: 'v1', audience: 'everyone', message: 'm2' }],
      approvals: [{ ...at, intent: 'i', approval: { id: 'a1', kind: 'command', summary: X, card: 'm3' } }],
    }
    await within(<Waiting n={waits}><Needs /></Waiting>)
    marked(8)
  })
})

describe("a refusal's words and details", () => {
  const refused = new Refused(422, { kind: 'invalid', code: 'nobody.knows_this', params: { name: `x${RLO}y` }, message: `no ${RLO}such` })
  it('the service\'s sentence, drawn when the dictionaries have none for its code, in place and as a failed read', async () => {
    await draw(
      <>
        <RefusalLine error={refused} />
        <FailedRead error={refused} retry={() => {}} />
      </>,
    )
    expect(page().split(`no ${SHOWN}such`)).toHaveLength(3)
  })
  it('the details copied', () => {
    expect(details(refused)).not.toContain(RLO)
    expect(details(refused)).toContain(`"message":"no ${SHOWN}such"`)
    expect(details(refused)).toContain(`"name":"x${SHOWN}y"`)
  })
})

// The guard: no file of the page draws a name, a title, a branch or a commit's subject as it came.
// Read from the source, one rule each for the three ways such a value is drawn: as a text child
// (`{x.name}`), as a tooltip, label or alt (`title={x.title}`), and inside a translated sentence
// (`t('k', {name: x.name})`). A value drawn through visible() is not one of them, nor one given to a shared
// component that draws it visible (`<Who name=…>`, `<ChipName name=…>`, `<ActDialog title=…>`).
// What it does not see: a name held in a variable of another name first (`{who}`, `{text}`);
// those places are held by the tests of their views.
const SRC = join(import.meta.dirname, '..')
const FILES = [join(SRC, 'next'), join(SRC, 'content/Chips.tsx'), join(SRC, 'ui/Tip.tsx'), join(SRC, 'agents/Mark.tsx')]
const PROP = String.raw`[\w$]+(?:\??\.[\w$]+)*\.(?:name|title|branch|subject)`
const RULES: [string, RegExp][] = [
  ['a text child', new RegExp(String.raw`(?<![=\w$])\{\s*(${PROP})\s*\}`, 'g')],
  ['a tooltip, label or alt', new RegExp(String.raw`\b(?:title|aria-label|alt)=\{\s*(${PROP})\s*\}`, 'g')],
  ['in a translated sentence', new RegExp(String.raw`\bt\(\s*['\`][^'\`]+['\`]\s*,\s*\{[^}]*?\b\w+:\s*(${PROP})\s*[,}]`, 'g')],
]
/** The shared components that draw these props visible themselves. */
const DRAWS_VISIBLE = new Set(['ActDialog'])
/** Names that are not another's text, by file: each with why. */
const NOT_ANOTHERS: Record<string, Record<string, string>> = {
  'next/app/GoTo.tsx': { 'i.name': 'an intent\'s page name, made of its number ("i14")' },
  'next/attention/Inbox.tsx': { 'g.name': "a gate's page name", 'a.task.name': "a task's page name", 's.name': "a task's page name", 'f.name': "a review's page name", 'd.title': 'drawn by its row, visible there' },
  'next/projects/PutOff.tsx': { 'i.name': "a review's page name", 'f.name': 'a finding\'s, made of its level and number ("P1-1")' },
  'next/chat/refs.tsx': { 'n.name': "a task's or an intent's page name (an agent's is drawn visible)" },
  'next/intents/Flow.tsx': { 'data.name': "a node's page name" },
  'next/chat/Composer.tsx': { 'o.name': 'a task\'s or an intent\'s page name in the "#" completion', 'stop.name': "the user's own file, too long a name to post", 'f.name': "the user's own file, not posted yet" },
}
const sources = (p: string): string[] =>
  p.endsWith('.tsx') ? [p] : readdirSync(p, { withFileTypes: true }).flatMap(e => (e.isDirectory() ? sources(join(p, e.name)) : e.name.endsWith('.tsx') && !e.name.includes('.test.') ? [join(p, e.name)] : []))

it('no file of the page draws a name, a title, a branch or a subject without visible()', () => {
  const found: string[] = []
  for (const file of FILES.flatMap(sources)) {
    const name = relative(SRC, file)
    const text = readFileSync(file, 'utf8')
    for (const [how, rule] of RULES)
      for (const m of text.matchAll(rule)) {
        const tag = [...text.slice(0, m.index).matchAll(/<([A-Za-z][\w.]*)/g)].at(-1)?.[1]
        if ((tag !== undefined && DRAWS_VISIBLE.has(tag)) || NOT_ANOTHERS[name]?.[m[1]] !== undefined) continue
        found.push(`${name}:${text.slice(0, m.index).split('\n').length} ${how}: ${m[1]}`)
      }
  }
  expect(found).toEqual([])
})
