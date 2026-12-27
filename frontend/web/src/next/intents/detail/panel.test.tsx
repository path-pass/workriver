// The picked task's panel (page.md 5.1a): what it draws of the service's answer for each kind and
// state, what it reads, and what of it moves when more comes. The present page's cases are in
// Added.test.tsx and TaskDetail.test.tsx.
import { act, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Refused, Unreachable } from '../../api/client'
import { Live } from '../../api/live'
import { RETRY_MS } from '../../api/stream'
import { LiveContext } from '../../api/useLive'
import type { Agent, Decider, IntentState, Line, TaskDetail, TaskOne, TaskRow, TeamState } from '../../api/wire'
import type { Address } from '../../app/address'
import { ShowConversation } from '../../app/showConversation'
import { SharedNeeds, type AllNeeds } from '../../attention/shared'
import { SharedAgents } from '../../chat/agents'
import { AnswersContext, HOLD_MS, useAnswers } from './answers'
import { DecisionsContext, useDecisions } from './decisions'
import { GateDraftsContext } from './drafts'
import { TaskPanel } from './Panel'
;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const got = vi.hoisted(() => ({ task: undefined as unknown, message: undefined as unknown, cards: {} as Record<string, unknown>, went: [] as unknown[], drop: vi.fn(), add: vi.fn() }))
vi.mock('../../api/calls', () => ({
  taskWhole: async () => {
    if (got.task instanceof Error) throw got.task
    return got.task
  },
  message: async (id: string) => {
    const one = got.cards[id] ?? got.message
    if (one instanceof Error) throw one
    return one
  },
}))
vi.mock('../../api/conversation', () => ({ answerGate: () => Promise.reject(new Unreachable('lost')), dropTask: got.drop, addToTask: got.add }))
vi.mock('../../app/route', () => ({ useLedTo: () => {}, go: (a: unknown) => got.went.push(a), goToTask: (project: string, t: { id: string; intent: string }) => got.went.push({ kind: 'intent', project, intent: t.intent, task: t.id }) }))

const ID = (n: number) => `0193a000-0000-7000-8000-00000000000${n}`
const at: Extract<Address, { kind: 'intent' }> = { kind: 'intent', project: 'p', intent: 'i1', task: ID(1), thread: 'm7', message: 'm8', talk: 'channel' }
const row = (n: number, o: Partial<TaskRow> = {}): TaskRow => ({ id: ID(n), intent: 'i1', no: n, line: 'l1', kind: 'implement', title: `task ${n}`, state: 'doing', agent: 'w', blind: false, after: [], ...o })
const rows = [row(1), row(2), row(3, { kind: 'review' })]
const whole = (o: Partial<TaskDetail> = {}, names?: TaskOne['names']): TaskOne => ({
  task: {
    ...row(1), text: 'Build the adapter', thread_root: 'm1', reviews: null, reviewed_sha: null, causes: [], asked: null, ran_model: null, delivery: null, result: null,
    delivery_note: null, evidence: [], findings: [], notes: [], predecessor_dropped: false, ...o,
  } as TaskDetail,
  names,
})
const worker = (o: Partial<Agent> = {}): Agent => ({
  id: 'w', machine: 'm', project: 'p', intent: 'i1', role: 'worker', name: 'worker-3', harness: 'claude', model: 'opus', generation: 1, turn: 0, state: 'working',
  state_since_ms: 0, unusable_reason: null, unusable_since_ms: null, started_by: null, start_error: null, runs_model: null, runs_version: null, closed_generation: null, blind: null, start_again: false, situation: { row: 'idle' }, ...o,
})
const lead = worker({ id: 'lead', role: 'teamlead', name: 'lead-14' })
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
  got.drop.mockReset().mockResolvedValue({})
  got.add.mockReset().mockResolvedValue({ note_made: 'n9' })
  show.mockClear()
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})
const settle = () => act(async () => await new Promise(r => setTimeout(r, 0)))
async function draw(answer: unknown, { agent = worker(), lead: leads = lead as Agent | undefined, read = true, decider = 'teamlead' as Decider, approvals = [] as unknown[], node = undefined as ReactNode, list = rows as TaskRow[] | undefined, failed = undefined as { error: unknown; retry: () => void } | undefined, intent = 'delegated' as IntentState, team = 'working' as TeamState | null } = {}) {
  got.task = answer
  const agents = { byId: read ? new Map([agent, ...(leads ? [leads] : [])].map(a => [a.id, a])) : undefined, error: undefined, retry: () => {} }
  const needs = { data: { approvals } as unknown as AllNeeds, error: undefined, retry: () => {} }
  await act(async () =>
    root.render(
      <TooltipProvider>
        <LiveContext.Provider value={live}>
          <SharedAgents.Provider value={{ project: 'p', intent: 'i1', agents }}>
            <SharedNeeds.Provider value={needs}>
              <ShowConversation.Provider value={show}><Answered>{node ?? <TaskPanel key={live as never} address={at} task={ID(1)} intentNo={14} decider={decider} intent={intent} team={team ?? undefined} lines={[line]} rows={failed ? undefined : list} failed={failed} narrow={false} />}</Answered></ShowConversation.Provider>
            </SharedNeeds.Provider>
          </SharedAgents.Provider>
        </LiveContext.Provider>
      </TooltipProvider>,
    ),
  )
  await settle()
}
/** What the page holds for its gates. */
function Answered({ children }: { children: ReactNode }) {
  const answers = useAnswers()
  return <AnswersContext.Provider value={answers}><GateDraftsContext.Provider value={answers.drafts}><DecisionsContext.Provider value={useDecisions()}>{children}</DecisionsContext.Provider></GateDraftsContext.Provider></AnswersContext.Provider>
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
    const facts = host.querySelector('[data-facts]')!
    expect(facts.textContent).toContain('claude · opus')
    expect(facts.textContent).toContain('i14#1task 1· feat/a')
    await press(facts.querySelector(`[data-chip="task"][data-id="${ID(2)}"]`))
    expect(got.went.pop()).toMatchObject({ kind: 'intent', intent: 'i1', task: ID(2) })
  })

  it('says since when its agent is idle on it, only while it is under way', async () => {
    await draw(whole(), { agent: worker({ state: 'idle', state_since_ms: 1_000 }) })
    // In the line that is kept for it: what wraps above does not change.
    expect(host.querySelector('[data-waits]')!.textContent).toContain('idle since')
    expect(host.querySelector('[data-facts]')!.textContent).not.toContain('idle since')
    act(() => root.render(null))
    await draw(whole({ state: 'delivered', delivery_note: 'done' }), { agent: worker({ state: 'idle' }) })
    expect(host.textContent).not.toContain('idle since')
  })

  const trace = () => host.querySelector('[aria-label="Its agent: harness and model"]')?.textContent
  // The record is written at the delivery (`asked`, `ran_model`): until then what its agent runs says it.
  it.each([
    [{}, 'claude · opus'],
    [{ runs_model: 'opus' }, 'claude · opus'],
    [{ runs_model: 'opus-5' }, 'claude · opus-5 · started with opus'],
    [{ model: null, runs_model: 'opus-5' }, 'claude · opus-5'],
    [{ harness: null, model: null }, 'harness not known · model not given'],
  ] as [Partial<Agent>, string][])('under way, says what its agent runs now: %o', async (o, said) => {
    await draw(whole(), { agent: worker(o) })
    expect(trace()).toBe(said)
  })

  it('delivered, says what was recorded, whatever its agent runs since', async () => {
    await draw(whole({ state: 'delivered', asked: { harness: 'codex', model: 'gpt' }, ran_model: 'gpt-2' }), { agent: worker({ runs_model: 'opus-5' }) })
    expect(trace()).toBe('codex · gpt-2 · started with gpt')
  })

  it('given to another agent, says that one\'s; to none, says so in the same place and has no trace', async () => {
    await draw(whole({ state: 'todo', agent: null }))
    expect(trace()).toBeUndefined()
    expect(host.querySelector('[data-facts]')!.textContent).toContain('not assigned')
    await again(whole())
    expect(trace()).toBe('claude · opus')
  })

  it('has the violet ground for a gate that waits, in the present words, and for nothing else', async () => {
    await draw(whole({ kind: 'gate', state: 'waiting', agent: null }))
    expect(head().hasAttribute('data-you')).toBe(true)
    expect(head().textContent).toBe('Manual step · Waiting for you')
    act(() => root.render(null))
    await draw(whole({ kind: 'gate', state: 'answered', agent: null }))
    expect(head().hasAttribute('data-you')).toBe(false)
  })
})

describe('the kinds of task, in the present words', () => {
  it.each([
    [{ kind: 'implement' }, 'Implement', 'lucide-check'],
    [{ kind: 'design' }, 'Design', 'lucide-drafting-compass'],
    [{ kind: 'research' }, 'Research', 'lucide-telescope'],
    [{ kind: 'tests' }, 'Tests', 'lucide-flask-conical'],
    [{ kind: 'review', subkind: 'code-review' }, 'Code review', 'lucide-eye'],
    [{ kind: 'review', subkind: 'security-review' }, 'Security review', 'lucide-eye'],
    [{ kind: 'review', subkind: 'architecture-review' }, 'Architecture review', 'lucide-eye'],
    [{ kind: 'gate', subkind: 'deploy' }, 'Manual deploy', 'lucide-rocket'],
    [{ kind: 'gate', subkind: 'test' }, 'Manual test', 'lucide-hand'],
    [{ kind: 'gate', subkind: 'decide' }, 'Confirm design', 'lucide-scale'],
    // A name this page does not know yet is drawn as its kind.
    [{ kind: 'gate', subkind: 'later' }, 'Manual step', 'lucide-hand'],
    [{ kind: 'review', subkind: 'later' }, 'Review', 'lucide-eye'],
  ] as const)('%o', async (its, word, icon) => {
    await draw(whole({ ...its, state: its.kind === 'gate' ? 'answered' : 'delivered', agent: null }))
    expect(head().textContent).toBe(`${word} · Done`)
    expect(head().querySelector('svg')!.classList).toContain(icon)
    // Only work that changes code is said to have no check.
    expect(host.textContent!.includes('No tests run')).toBe(its.kind === 'implement')
  })

  it('tests report first, then what they found, as findings', async () => {
    await draw(whole({ kind: 'tests', state: 'delivered', delivery: 'm9', delivery_note: 'Ran them all', findings: [{ id: 'f1', task: ID(1), no: 1, name: 'P2-1', level: 'p2', text: 'It fails twice', impact: 'i', places: ['a.rs'], state: 'open', decided_note: null }] as unknown as TaskDetail['findings'] }))
    const out = host.querySelector('[data-io="output"]')!.textContent!
    expect(out.indexOf('Ran them all')).toBeGreaterThan(-1)
    expect(out.indexOf('It fails twice')).toBeGreaterThan(out.indexOf('Ran them all'))
  })
})

describe('who made it, and its times', () => {
  const times = () => host.querySelector('[data-times]')!.textContent!
  it('names the agent or you, and says only what has come', async () => {
    await draw(whole({ made_by: 'lead', made_at: '2026-11-20T10:00:00Z' }, NAMES))
    expect(times()).toMatch(/^Made by lead-14 · [^·]*2026[^·]*$/)
    act(() => root.render(null))
    await draw(whole({ made_by: 'user', made_at: '2026-11-20T10:00:00Z', started_at: '2026-11-20T11:00:00Z', delivered_at: '2026-11-20T12:00:00Z' }))
    expect(times()).toMatch(/^Made by you · .* · started .* · delivered /)
  })

  it('a delivery corrected says when, beside Output', async () => {
    const output = () => host.querySelector('[data-io="output"] h3')!.textContent!
    await draw(whole({}))
    expect(output()).toBe('Output')
    act(() => root.render(null))
    await draw(whole({ amended_at: '2026-11-20T13:00:00Z' }))
    expect(output()).toMatch(/^Outputamended .*2026/)
  })

  it('a review started on a delivery amended since says that it read an earlier one', async () => {
    const heading = () => host.querySelector('[data-io="input"] h3')!.textContent!
    for (const [read_earlier, says] of [[undefined, 'Input'], [true, 'Inputit read an earlier delivery']] as const) {
      act(() => root.render(null))
      await draw(whole({ kind: 'review', reviews: ID(2), read_earlier }))
      expect(heading()).toBe(says)
    }
  })
})

describe('a request its agent waits on', () => {
  // `task`, what its agent does now, is always this one: what decides is where the card is.
  const need = (card: string, agent = 'w') => ({ approval: { id: `a-${card}`, card, kind: 'command', summary: 'rm' }, agent, agent_name: 'worker-3', task: { id: ID(1), name: 'x' }, intent: 'i1', project: 'p', since: '' })
  const inThread = (root: string | null) => ({ message: { place: { channel: { kind: 'intent', id: 'i1' }, root } } })
  beforeEach(() => (got.cards = { m9: inThread('m1'), m8: inThread('m7'), m6: inThread(null) }))

  it('is one line that opens its card in the task\'s thread, and shows the conversation', async () => {
    await draw(whole(), { approvals: [need('m8'), need('m9')] })
    await settle()
    const line = host.querySelector('[data-waits]')!
    expect(line.textContent).toBe('worker-3 asks to run a command·open the card')
    await press(line.querySelector('button'))
    expect(got.went.pop()).toMatchObject({ task: ID(1), message: 'm9' })
    expect(show).toHaveBeenCalledOnce()
  })

  it.each([
    ['asked for a task it had before', [need('m8')]],
    ['asked in a channel', [need('m6')]],
    ['asked in this thread by the agent that had it before', [need('m9', 'other')]],
    ['settled', []],
  ])('%s: says nothing here; its place is there all the same', async (_, approvals) => {
    await draw(whole(), { agent: worker({ state: 'blocked' }), approvals })
    await settle()
    expect(host.querySelector('[data-waits]')!.textContent).toBe('')
  })

  it("a blind review's is shown to the user too", async () => {
    await draw(whole({ kind: 'review', blind: true }), { approvals: [need('m9')] })
    await settle()
    expect(host.querySelector('[data-waits]')!.textContent).toContain('asks to run a command')
  })

  it.each(['delivered', 'dropped'] as const)('its place stays when the open task is %s, and is not there for one opened so', async state => {
    await draw(whole())
    await again(whole({ state }))
    expect(host.querySelector('[data-waits]')).not.toBeNull()
    act(() => root.render(null))
    await draw(whole({ state }))
    expect(host.querySelector('[data-waits]')).toBeNull()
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

  it('cuts a long addition like the text, each with its own "show more"; the delivery note is whole', async () => {
    await draw(whole({ state: 'delivered', delivery_note: 'the note', notes: [note(0, 'long')] }, NAMES))
    expect(input().querySelectorAll('.prose-fold')).toHaveLength(2)
    expect(output().querySelector('.prose-fold')).toBeNull()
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
    expect(input().querySelector('ul')!.className).not.toMatch(/(^| )hidden/)
    await press(came)
    expect(input().querySelectorAll('[data-held], [data-came]')).toHaveLength(0)
    expect(input().textContent).toContain('second')
  })

  it.each(['implement', 'review', 'gate'] as const)('%s: an addition to a finding that caused it is held behind the same line, with one of its own', async kind => {
    const cause = (...notes: ReturnType<typeof note>[]) => ({ kind, causes: ['f1'], cause_finding: { id: 'f1', task: ID(3), no: 1, name: 'P2-1', level: 'p2', text: 'Read twice', impact: 'i', places: ['a.rs'], state: 'accepted', decided_note: null, notes } }) as unknown as Parameters<typeof whole>[0]
    const shot = { ...note(1, 'slower yet'), files: [{ id: 'a1', name: 'shot.png', mime: 'image/png', size: 9 }] } as ReturnType<typeof note>
    await draw(whole(cause(), NAMES))
    await again(whole(cause(shot), NAMES))
    const list = () => input().querySelector('[data-cause] ul[aria-label="1 addition"]')!
    expect(list().className).toMatch(/(^| )hidden/)
    expect(input().querySelector('[data-came]')!.textContent).toBe('1 new addition')
    await again(whole({ ...cause(shot), notes: [note(0, 'first')] }, NAMES))
    expect(input().querySelector('[data-came]')!.textContent).toBe('2 new additions')
    expect(input().querySelectorAll('[data-held]')).toHaveLength(2)
    await press(input().querySelector('[data-came]'))
    expect(input().querySelectorAll('[data-held], [data-came]')).toHaveLength(0)
    expect(list().className).not.toMatch(/(^| )hidden/)
    expect(list().textContent).toContain('slower yet')
  })

  it('the first addition, held, leaves no trace of its list on a narrow panel', async () => {
    await draw(whole())
    await again(whole({ notes: [note(0, 'first')] }, NAMES))
    expect(input().querySelector('ul')!.className).toMatch(/(^| )hidden/)
    await press(input().querySelector('[data-came]'))
    expect(input().querySelector('ul')!.className).not.toMatch(/(^| )hidden/)
  })

  it.each(['implement', 'review', 'gate'] as const)('%s: names the finding that caused it, and opens its review', async kind => {
    await draw(whole({ kind, causes: ['f1'], cause_finding: { id: 'f1', task: ID(3), no: 2, name: 'P2-1', level: 'p2', text: `Read twice, as in ${ID(2)} and ${ID(9)}`, impact: 'i', places: ['a.rs'], state: 'accepted', decided_note: null, decided_by: null, decided_at: null, decided_before: null } }, { [ID(2)]: { kind: 'task', name: 'i14#2', title: 'task 2', project: 'p', intent: 'i1', earlier: false }, [ID(9)]: { kind: 'not_here' } }))
    const cause = input().querySelector('[data-cause]')!
    expect(cause.textContent).toBe('FindingsReviewP2-1Read twice, as in i14#2 task 2 and 0193a000 not here')
    expect(cause.querySelector('button button')).toBeNull()
    await press(cause.querySelector('button'))
    expect(got.went.pop()).toEqual({ kind: 'intent', project: 'p', intent: 'i1', task: ID(3), finding: 'f1' })
    await press(cause.querySelector('[data-chip="task"]'))
    expect(got.went.pop()).toMatchObject({ task: ID(2) })
  })

  it("a review names the task it looks at and the commit; one of no task has no such line", async () => {
    await draw(whole({ kind: 'review', reviews: ID(2), reviewed_sha: 'a1b2c3d4e5' }))
    expect(input().textContent).toContain('Changes from i14#2 task 2 · a1b2c3d4')
    act(() => root.render(null))
    await draw(whole({ kind: 'review' }))
    expect(input().textContent).not.toContain('Changes from')
  })

  it('a gate with an addition, a check and a cause shows all three, waiting and once answered', async () => {
    const all = { kind: 'gate', agent: null, notes: [note(0, 'try Safari')], evidence: [{ id: 'e1', command: 'npm test', result: '3 passed', at: '' }], causes: ['f1'], cause_finding: { id: 'f1', task: ID(3), no: 2, name: 'P2-1', level: 'p2', text: 'Read twice', state: 'accepted', decided_note: null, decided_by: null, decided_at: null, decided_before: null } } as unknown as Partial<TaskDetail>
    await draw(whole({ ...all, state: 'waiting' }, NAMES))
    for (const state of ['waiting', 'answered'] as const) {
      await again(whole({ ...all, state }, NAMES))
      expect(input().textContent).toContain('try Safari')
      expect(input().textContent).toContain('Read twice')
      expect(output().textContent).toContain('npm test')
      expect(output().textContent).toContain('3 passed')
    }
  })

  it.each([
    ['confirms', undefined], ['asks', [{ id: 'a', label: 'One', needs_note: false }, { id: 'b', label: 'Two', needs_note: false }]],
  ])('a gate that %s: only a problem is sent until all it asks about is whole here; a text not read says so and is read again', async (_, options) => {
    vi.spyOn(console, 'warn').mockImplementation(() => {})
    const asked = (n: number, o: object = {}) => ({ task: ID(n), kind: 'research', title: `task ${n}`, note: `beginning ${n}`, note_long: true, delivery: `m${n}`, files: [], under_review: false, revises: false, ...o })
    // One short, two long, and one whose beginning no read had.
    const gate = { kind: 'gate', state: 'waiting', agent: null, options, asks: [asked(2), asked(3), asked(4, { note: 'short', note_long: false }), asked(5, { note: undefined, note_long: false })] } as unknown as Partial<TaskDetail>
    const letter = (n: number) => ({ message: { text: `beginning ${n} and line 13`, place: {} } })
    const refused = new Refused(500, { code: 'fault', message: 'no' } as never)
    got.message = refused
    got.cards = { m2: letter(2) }
    await draw(whole(gate))
    const places = () => [...input().querySelectorAll('[data-asked-whole]')]
    const submit = () => output().querySelector<HTMLButtonElement>('button[type="submit"]')!
    const pick = async (label: string) => press([...output().querySelectorAll('[role="radio"]')].find(b => b.textContent!.includes(label) || b.getAttribute('value') === label)!)
    const retry = async (k: number) => { await press(places()[k]!.querySelector('button')); await act(async () => await new Promise(r => setTimeout(r, 250))) }
    const form = () => act(async () => void output().querySelector('form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })))
    const sent = () => output().querySelector('[data-answer="here"]') !== null
    if (options) await pick('a')
    expect(places().map(p => [p.getAttribute('data-asked-whole'), p.textContent])).toEqual([
      ['here', 'beginning 2 and line 13'], ['failed', expect.stringMatching(/^beginning 3.*Try again$/)], ['failed', expect.stringMatching(/Try again$/)],
    ])
    expect([submit().disabled, output().querySelector('[data-unread]') !== null]).toEqual([true, true])
    // Enter in the form is a way to send, too.
    await form()
    expect(sent()).toBe(false)
    // A problem is no yes.
    await pick('Problem')
    expect([submit().disabled, output().querySelector('[data-unread]')]).toEqual([false, null])
    await pick(options ? 'Answer' : 'Done')
    got.cards = { m2: letter(2), m3: letter(3) }
    await retry(1)
    expect([places()[1]!.textContent, submit().disabled]).toEqual(['beginning 3 and line 13', true])
    got.cards = { m2: letter(2), m3: letter(3), m5: letter(5) }
    await retry(2)
    expect([places()[2]!.textContent, submit().disabled, output().querySelector('[data-unread]')]).toEqual(['beginning 5 and line 13', false, null])
    // It is of what is here now: every read is made again when the stream connects again, and one
    // text goes as the other comes. The page never holds both, and takes no yes in between.
    const reads = async (cards: Record<string, unknown>) => { got.cards = cards; await act(async () => { live.first(); await new Promise(r => setTimeout(r, 250)) }) }
    const all = { m2: letter(2), m3: letter(3), m5: letter(5) }
    for (const lost of ['m2', 'm3', 'm5', 'm2']) {
      await reads({ ...all, [lost]: refused })
      expect([places().filter(p => p.getAttribute('data-asked-whole') === 'here').length, submit().disabled], lost).toEqual([2, true])
      await form()
      expect(sent()).toBe(false)
    }
    // Nothing answered at all takes nothing from the page: what it holds is still whole.
    await reads(all)
    await reads({ ...all, m3: new Unreachable('lost') })
    expect([places().every(p => p.getAttribute('data-asked-whole') === 'here'), submit().disabled]).toEqual([true, false])
    // What was pressed stands, though a text goes after it; taken back, the next yes waits for the text.
    await (options ? press(submit()) : form())
    expect(sent()).toBe(true)
    await reads({ ...all, m3: refused })
    expect(sent()).toBe(true)
    await press([...output().querySelectorAll('button')].find(b => b.textContent === 'Undo')!)
    expect([sent(), submit().disabled]).toEqual([false, true])
    await form()
    expect(sent()).toBe(false)
    await reads(all)
    expect(submit().disabled).toBe(false)
    got.cards = {}
  })

  it.each([['m2', 'm3'], ['m3', 'm2']])('of one read, a refused text (%s) is not here though another (%s) had no answer; that one keeps its words and is read again', async (refused, lost) => {
    vi.spyOn(console, 'warn').mockImplementation(() => {})
    const no = new Refused(500, { code: 'fault', message: 'no' } as never)
    const all = Object.fromEntries(['m2', 'm3'].map(m => [m, { message: { text: `all of ${m}`, place: {} } }]))
    const asks = ['m2', 'm3'].map((m, k) => ({ task: ID(k + 2), kind: 'research', title: m, note: 'beginning', note_long: true, delivery: m, files: [], under_review: false, revises: false }))
    const reads = async (cards: Record<string, unknown>) => { got.cards = { ...all, ...cards }; await act(async () => { live.first(); await new Promise(r => setTimeout(r, 250)) }) }
    const seen = () => [...input().querySelectorAll('[data-asked-whole]')].map(p => [p.getAttribute('data-asked-whole'), p.textContent])
    const submit = () => output().querySelector<HTMLButtonElement>('button[type="submit"]')!
    const form = () => act(async () => void output().querySelector('form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })))
    const sent = () => output().querySelector('[data-answer="here"]') !== null
    const mixed = asks.map(a => (a.delivery === refused ? ['failed', expect.stringMatching(/^beginning.*Try again$/)] : ['here', `all of ${lost}`]))
    got.cards = all
    await draw(whole({ kind: 'gate', state: 'waiting', agent: null, asks } as unknown as Partial<TaskDetail>))
    await reads({ [refused]: no, [lost]: new Unreachable('lost') })
    expect([seen(), submit().disabled]).toEqual([mixed, true])
    await form()
    expect(sent()).toBe(false)
    // It is owed: made again by itself, with no press and no new connection.
    got.cards = all
    await act(async () => await new Promise(r => setTimeout(r, RETRY_MS[0]! + 250)))
    expect(submit().disabled).toBe(false)
    await form()
    await reads({ [refused]: no, [lost]: new Unreachable('lost') })
    expect(sent(), 'a press already made stands').toBe(true)
    await press([...output().querySelectorAll('button')].find(b => b.textContent === 'Undo')!)
    expect([sent(), seen(), submit().disabled]).toEqual([false, mixed, true])
    got.cards = {}
  })

  // Markup is shown as it was written: a condition inside it can be read before the yes.
  it('what a gate asks about shows its raw markup: a short note that is one block, and a block past the beginning of a long one', async () => {
    const asks = [
      { task: ID(2), title: 'a', note: '<div>Only on a Mac.</div>', note_long: false, delivery: 'm2' },
      { task: ID(3), title: 'b', note: 'It is so.', note_long: true, delivery: 'm3' },
    ].map(a => ({ kind: 'design', files: [], under_review: false, revises: false, ...a }))
    got.cards = { m3: { message: { text: 'It is so.\n\n<div>\nNot before June.\n</div>', place: {} } } }
    await draw(whole({ kind: 'gate', state: 'waiting', agent: null, asks } as unknown as Partial<TaskDetail>))
    const said = input().querySelector('[data-asks]')!.textContent!
    expect(said).toContain('<div>Only on a Mac.</div>')
    expect(said).toMatch(/It is so\.\s*<div>\s*Not before June\.\s*<\/div>/)
    got.cards = {}
  })

  it('a gate shows the design it asks about, with its note and the way to it, waiting and once answered; about none, it says so', async () => {
    const asks = [{ task: ID(2), kind: 'design', title: 'task 2', note: 'Tokens in the keychain', note_long: false, delivery: 'm2', files: [], under_review: false, revises: false }]
    // One delivered since is in the read and is not drawn as what it asks about.
    const earlier = [{ ...asks[0]!, task: ID(3), title: 'task 3', note: 'Tokens in a file', in_place_of: ID(2) }]
    const gate = { kind: 'gate', agent: null, asks, earlier } as unknown as Partial<TaskDetail>
    await draw(whole({ ...gate, state: 'waiting' }))
    for (const state of ['waiting', 'answered'] as const) {
      await again(whole({ ...gate, state }))
      // The mark's room is there, the mark is not.
      expect([...input().querySelectorAll('[data-asks] .invisible')].map(e => e.textContent)).toEqual(['amended since'])
      expect(input().querySelector('[data-asks]')!.textContent).toBe('What this asks abouti14#2 task 2amended sinceTokens in the keychain')
      expect(host.textContent).not.toContain('Tokens in a file')
    }
    // Amended since: the text stays the one it asks about, and says so.
    await again(whole({ ...gate, state: 'waiting', asks: [{ ...asks[0]!, amended_since: true }] } as unknown as Partial<TaskDetail>))
    expect(input().querySelector('[data-asks]')!.textContent).toBe('What this asks abouti14#2 task 2amended sinceTokens in the keychain')
    expect(input().querySelector('[data-asks] .invisible')).toBeNull()
    expect(input().querySelector('[data-asks] [data-amended]')!.textContent).toBe('amended since')
    await press(input().querySelector('[data-asks] [data-chip="task"]')!)
    expect(got.went.pop()).toMatchObject({ task: ID(2) })
    await again(whole({ ...gate, state: 'waiting', asks: [] }))
    expect(input().querySelector('[data-asks]')!.textContent).toBe('This asks about no delivered design.')
    await again(whole({ ...gate, state: 'todo', asks: undefined }))
    expect(input().querySelector('[data-asks]')).toBeNull()
  })

  it('a gate that never comes to wait, a task before it dropped, says why, and invites no answer', async () => {
    await draw(whole({ kind: 'gate', state: 'todo', agent: null, predecessor_dropped: true }))
    expect(input().textContent).toContain('The task before it was dropped.')
    expect(host.textContent).not.toContain('can still be answered')
    expect(output().textContent).toBe('OutputNot waiting for you yet.')
  })

  it('a gate that waits says that a task before it was dropped and that it can be answered; one that ended says neither', async () => {
    await draw(whole({ kind: 'gate', state: 'waiting', agent: null, predecessor_dropped: true }))
    expect(input().textContent).toContain('The task before it was dropped; this step can still be answered.')
    await again(whole({ kind: 'gate', state: 'dropped', agent: null, predecessor_dropped: true }))
    expect(input().textContent).not.toContain('The task before it was dropped')
  })

  it('draws ids as chips by the names of the read; without names (a blind reader) as written', async () => {
    const text = `see ${ID(2)} and ${ID(9)}`
    await draw(whole({ text }, { [ID(2)]: { kind: 'task', name: 'i14#2', title: 'task 2', project: 'p', intent: 'i1', earlier: false }, [ID(9)]: { kind: 'not_here' } }))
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
    [{ kind: 'review', state: 'todo' }, 'Not started yet.'],
    [{ kind: 'review', state: 'doing' }, 'Nothing yet.'],
    [{ kind: 'review', state: 'delivered', delivery_note: 'looked at all of it' }, 'No problems found.looked at all of it'],
    [{ kind: 'review', state: 'dropped' }, ''],
    [{ kind: 'gate', state: 'todo', agent: null }, 'Not waiting for you yet.'],
    [{ kind: 'gate', state: 'dropped', agent: null }, ''],
  ] as [Partial<TaskDetail>, string][])('%o', async (o, said) => {
    await draw(whole(o))
    expect(output().textContent).toBe(`Output${said}`)
  })

  // What the intent's list says of these tasks is not asked: it is read apart, and is late, or fails.
  it.each([
    [{}, 'open', ['Not confirmed yet: no gate asks about it', '']],
    [{ gate: ID(2) }, 'open', ['Not confirmed yet:i14#2 task 2', '']],
    [{ gate: ID(2), confirmed: true }, 'confirmed', ['Confirmed ini14#2 task 2', '']],
    [{ gate: ID(2), confirmed: true, amended_since: true }, 'confirmed', ['Confirmed ini14#2 task 2', 'amended since']],
    [{ gate: ID(2), confirmed: false, at_work: ID(3) }, 'refused', ['Not confirmed ini14#2 task 2', 'Being revised ini14#3 task 3']],
    [{ gate: ID(2), confirmed: false, replaced_by: ID(3) }, 'refused', ['Not confirmed ini14#2 task 2', 'Revised ini14#3 task 3']],
    [{ gate: ID(2), confirmed: true, amended_since: true, replaced_by: ID(3), at_work: ID(4) }, 'confirmed', ['Confirmed ini14#2 task 2', 'amended since ·Revised ini14#3 task 3', 'Being revised ini14#4 task 4']],
  ] as [TaskDetail['standing'], string, string[]][])('a delivered design says how it stands: %o', async (standing, state, said) => {
    const names = Object.fromEntries([2, 3, 4].map(n => [ID(n), { kind: 'task', name: `i14#${n}`, title: `task ${n}`, project: 'p', intent: 'i1', earlier: false }])) as TaskOne['names']
    const lists: Parameters<typeof draw>[1][] = [
      { list: [2, 3, 4].map(n => row(n, { state: 'doing' })) as TaskRow[] },
      { list: [2, 3, 4].map(n => row(n, { state: 'delivered' })) as TaskRow[] },
      { list: undefined },
      { failed: { error: new Error('refused'), retry: () => {} } },
    ]
    for (const list of lists) {
      await draw(whole({ kind: 'design', state: 'delivered', delivery_note: 'In the keychain', standing }, names), list)
      const box = output().querySelector('[data-standing]')!
      expect(box.getAttribute('data-standing')).toBe(state)
      expect([...box.children].map(l => l.textContent)).toEqual(said)
      act(() => root.render(null))
    }
  })

  it('of a gate that waits: the form, and its checks under it; once answered, the answer with its files, and no form', async () => {
    const answers = [{ id: 'a1', task: ID(1), result: 'problem', text: `blank, see ${ID(2)}`, at: '2026-11-21T10:00:00Z', progress: 'confirmed', reason: null, word: 'took_effect', files: [{ id: 'f1', name: 'log.txt', mime: 'text/plain', size: 1024 }], said: null }] as unknown as TaskDetail['answers']
    await draw(whole({ kind: 'gate', state: 'waiting', agent: null, evidence: [{ id: 'e1', task: ID(1), by: 'w', command: 'cargo test', result: '12 passed', outcome: 'passed' }] }))
    const form = output().querySelector('[data-gate-form]')!
    expect(form.compareDocumentPosition(output().querySelector('.check')!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
    await again(whole({ kind: 'gate', state: 'answered', agent: null, answers }, { [ID(2)]: { kind: 'task', name: 'i14#2', title: 'task 2', project: 'p', intent: 'i1', earlier: false } }))
    expect(output().querySelector('[data-gate-form]')).toBeNull()
    expect(output().querySelector('[data-answer="confirmed"]')!.textContent).toMatch(/^Problem · .*blank, see i14#2 task 2log\.txt1 kBCopy message/)
  })

  // What a gate says of its answer changes with each of these alone: the delivery, its agent, that agent's machine.
  it.each([
    ['the list read', rows.map(r => (r.id === ID(1) ? { ...r, kind: 'gate' as const } : r)), undefined],
    ['the list not read', undefined, { error: new Error('no'), retry: () => {} }],
  ])('a gate is read again on a notice of its delivery, its agent or its machine alone: %s', async (_, list, failed) => {
    const answered = (word: string) => whole({ kind: 'gate', state: 'answered', answers: [{ id: 'a1', task: ID(1), result: 'done', text: null, at: '2026-11-20T10:00:00Z', progress: 'confirmed', reason: null, word: 'took_effect', files: [], said: { kind: 'message', agent: 'lead', word, reason: null, beside: null, since: null, take_back: null } }] } as never)
    await draw(answered('not_delivered'), { list, failed })
    for (const [kind, word] of [['deliveries', 'in_progress'], ['agents', 'not_delivered'], ['projects', 'took_effect']] as const) {
      const before = host.textContent
      got.task = answered(word)
      await act(async () => { await new Promise(r => setTimeout(r, 210)); live.notice({ kinds: [kind] }); await new Promise(r => setTimeout(r, 0)) })
      expect(host.textContent, kind).not.toBe(before)
    }
  })

  const given = (o: object) => ({ id: 'a9', task: ID(1), result: 'problem', text: 'seen by another', at: '2026-11-20T10:00:00Z', progress: 'confirmed', reason: null, files: [{ id: 'f9', name: 'theirs.txt', mime: 'text/plain', size: 4 }], ...o })
  it.each([
    ['answered elsewhere', { state: 'answered', answers: [given({})] }, 'theirs.txt'],
    ['answered with the same words and other files', { state: 'answered', answers: [given({ result: 'done', text: null })] }, 'theirs.txt'],
    ['dropped', { state: 'dropped', answers: [] }, null],
  ])('a gate found %s after an answer no reply came for is drawn as it is, before the panel reads it again and after', async (_, over, file) => {
    vi.spyOn(console, 'warn').mockImplementation(() => {})
    const gate = (o: object) => whole({ kind: 'gate', agent: null, ...o } as never)
    await draw(gate({ state: 'waiting', answers: [] }))
    vi.useFakeTimers()
    try {
      got.task = gate(over)
      await act(async () => host.querySelector<HTMLButtonElement>('[data-gate-form] [type=submit]')!.click())
      await act(async () => await vi.advanceTimersByTimeAsync(HOLD_MS))
    } finally {
      vi.useRealTimers()
    }
    const drawn = () => {
      expect([host.querySelector('[data-gate-form]'), host.querySelector('[data-sent]'), head().hasAttribute('data-you')]).toEqual([null, null, false])
      expect([...output().querySelectorAll('[data-answer]')].map(a => [a.getAttribute('data-answer'), a.textContent!.includes('theirs.txt')])).toEqual(file ? [['confirmed', true]] : [])
    }
    drawn()
    // A read of the panel that was on its way since before still says waiting: it is the older one.
    await again(gate({ state: 'waiting', answers: [] }))
    drawn()
    await again(gate(over))
    drawn()
  })

  it.each(['implement', 'review', 'gate'] as const)('%s: has each check with its mark, its command and its result; no mark on one that was not said', async kind => {
    const check = (id: string, outcome: 'passed' | 'failed' | null) => ({ id, task: ID(1), by: 'w', command: 'cargo test', result: 'as it said', outcome })
    await draw(whole({ kind, evidence: [check('e1', 'passed'), check('e2', 'failed'), check('e3', null)] }))
    const list = [...output().querySelectorAll('.check')]
    expect(list.map(x => [x.getAttribute('data-result'), x.querySelector('.sr-only')?.textContent, x.querySelectorAll(':scope > .ic').length])).toEqual([['passed', 'Passed', 1], ['failed', 'Failed', 1], [null, undefined, 0]])
    expect(list[2]!.textContent).toBe('cargo testas it said')
  })

  it('of a review: its findings, then its note, then its checks; what each led to, by the read', async () => {
    const f = (o: object) => ({ id: 'f1', task: ID(1), no: 1, name: 'P1-1', level: 'p1', text: 'it breaks', impact: 'i', places: ['a.rs'], state: 'accepted', decided_note: 'right', fix_task: ID(2), leads_to: [ID(2), ID(3)], ...o })
    await draw(whole({ kind: 'review', state: 'delivered', delivery_note: 'the note', findings: [f({}), f({ id: 'f2', no: 2, name: 'P3-1', level: 'p3', state: 'open', leads_to: [] })], evidence: [{ id: 'e1', command: 'npm test', result: '3 passed' }] } as unknown as Partial<TaskDetail>))
    expect(output().textContent).toMatch(/^OutputP11P1-1it breaksAccepted by the teamlead· Leads toi14#2 .*i14#3 .*P31P3-1it breaks.*The teamlead decidesthe notenpm test3 passed$/)
  })

  it('names every finding it answers, of each review, and opens that one', async () => {
    const of = (id: string, task: string, name: string) => ({ id, task, no: 1, name, level: 'p2', text: `problem ${id}`, impact: 'i', places: ['a.rs'], state: 'accepted', decided_note: null, decided_by: null })
    await draw(whole({ causes: ['f1', 'f2', 'f3'], cause_findings: [of('f1', ID(3), 'P2-1'), of('f2', ID(2), 'P1-1'), of('f3', ID(3), 'P2-2')] as unknown as TaskDetail['cause_findings'] }))
    const rows = [...host.querySelectorAll('[data-cause] .cause')]
    expect(rows.map(r => /problem (f\d)/.exec(r.textContent!)![1])).toEqual(['f1', 'f3', 'f2'])
    await press(rows[2]!.querySelector('button'))
    expect(got.went.pop()).toMatchObject({ task: ID(2), finding: 'f2' })
  })

  it.each([
    ['the teamlead runs', {}, 'The teamlead decides'],
    ["the intent's are the user's", { decider: 'user' }, 'Waiting for you'],
    ['no teamlead', { lead: undefined }, 'No teamlead running: yours to decide'],
    ['it is stopped', { lead: { ...lead, state: 'stopped' } }, 'No teamlead running: yours to decide'],
    ['the agents are not read: nothing is claimed', { read: false }, 'The teamlead decides'],
  ] as const)('whose an open finding is to decide: %s', async (_, o, said) => {
    const f = { id: 'f1', task: ID(1), no: 1, name: 'P1-1', level: 'p1', text: 'it breaks', impact: 'i', places: ['a.rs'], state: 'open', decided_note: null, decided_by: null, leads_to: [] }
    // `lead: undefined` is none, where one left out is the running one.
    await draw(whole({ kind: 'review', state: 'delivered', findings: [f] as unknown as TaskDetail['findings'] }), 'lead' in o && o.lead === undefined ? { lead: worker({ id: 'w2' }) } : { ...o })
    expect(output().querySelector('[data-became]')!.textContent).toContain(said)
  })

  const file = (name: string) => ({ id: name, name, mime: 'text/plain', size: 9 })
  const found = { id: 'f1', task: ID(1), no: 1, name: 'P1-1', level: 'p1', text: 'it breaks', impact: 'i', places: ['a.rs'], state: 'open', decided_note: null, fix_task: null, leads_to: [], files: [file('found.log')] }
  const filesIn = (x: Element | null | undefined) => [...(x?.querySelectorAll('[data-file]') ?? [])].map(b => b.getAttribute('data-file'))
  it("draws each record's files with it: under the note, on its check's row, in the unfolded finding", async () => {
    const evidence = [{ id: 'e1', command: 'npm test', result: '3 passed', outcome: 'passed', files: [file('run.log')] }, { id: 'e2', command: 'npm run lint', result: 'clean', outcome: 'passed' }]
    await draw(whole({ kind: 'review', state: 'delivered', delivery_note: 'the note', delivery_files: [file('notes.txt')], findings: [found], evidence } as unknown as Partial<TaskDetail>))
    expect(filesIn(output())).toEqual(['notes.txt', 'run.log'])
    expect([...output().querySelectorAll('.check')].map(filesIn)).toEqual([['run.log'], []])
    await act(async () => output().querySelector<HTMLButtonElement>('.fchev')!.click())
    expect(filesIn(output().querySelector('[data-finding]'))).toEqual(['found.log'])
  })

  it('draws what was added, with its files: to a task, to a finding in its details, and under the task the finding caused', async () => {
    const added = [{ id: 'n1', by: 'w', at: '2026-12-20T10:00:00Z', text: 'and here', files: [file('more.log')] }]
    const over = { state: 'delivered', delivery_note: 'the note', notes: [{ ...added[0], id: 'n2', files: [file('task.log')] }] }
    await draw(whole({ ...over, kind: 'review', findings: [{ ...found, files: [], notes: added }] } as unknown as Partial<TaskDetail>))
    expect(filesIn(input())).toEqual(['task.log'])
    await act(async () => output().querySelector<HTMLButtonElement>('.fchev')!.click())
    expect(output().querySelector('[data-finding] li')!.textContent).toContain('and here')
    expect(filesIn(output().querySelector('[data-finding]'))).toEqual(['more.log'])
    act(() => root.render(null))
    await draw(whole({ ...over, notes: [], causes: ['f1'], cause_finding: { ...found, task: ID(3), files: [], notes: added } } as unknown as Partial<TaskDetail>))
    const cause = host.querySelector('[data-cause]')!
    expect(cause.querySelector('[data-cause-of="f1"] li')!.textContent).toMatch(/ added · .*and here/)
    expect(filesIn(cause)).toEqual(['more.log'])
  })

  it('a decision names the agent the record says, closed since and in no list', async () => {
    const f = { ...found, files: [], state: 'accepted', decided_by: 'gone', decided_at: '2026-12-20T10:00:00Z' }
    await draw(whole({ kind: 'review', state: 'delivered', findings: [f] } as unknown as Partial<TaskDetail>, { gone: { kind: 'agent', name: 'lead-9' } }))
    expect(output().querySelector('[data-decider]')!.getAttribute('aria-label')).toBe('lead-9')
  })

  it('two causes of one name, of two reviews: each has its own additions and files under it, held at any width', async () => {
    const cause = (id: string, review: number, more: object = {}) => ({ ...found, id, name: 'P2-1', task: ID(review), text: `of ${review}`, files: [file(`${id}.log`)], notes: [], ...more })
    const task = (...of: object[]) => whole({ causes: ['f1', 'f2'], cause_findings: of } as unknown as Partial<TaskDetail>)
    await draw(task(cause('f1', 3), cause('f2', 2)))
    await again(task(cause('f1', 3, { notes: [{ id: 'n1', by: 'w', at: '2026-12-20T10:00:00Z', text: 'only here', files: [file('more.log')] }] }), cause('f2', 2)))
    const of = (id: string) => host.querySelector(`[data-cause-of="${id}"]`)!
    expect(of('f1').querySelector('ul')!.className).toMatch(/(^| )hidden( |$)/)
    expect(of('f1').querySelector('ul')!.className).not.toContain('@min-')
    expect(input().querySelector('[data-came-place]')!.className).not.toContain('hidden')
    await press(input().querySelector('[data-came]'))
    expect([filesIn(of('f1')), filesIn(of('f2'))]).toEqual([['f1.log', 'more.log'], ['f2.log']])
    expect([of('f1').textContent!.includes('only here'), of('f2').textContent!.includes('only here')]).toEqual([true, false])
  })

  it("an outside tracker's address an agent wrote is a link of the web, or no link", async () => {
    const f = (id: string, url: string) => ({ ...found, id, name: id, files: [], external: { system: 's', key: id, url } })
    await draw(whole({ kind: 'review', state: 'delivered', findings: [f('a', 'https://x.example/1'), f('b', 'javascript:alert(1)')] } as unknown as Partial<TaskDetail>))
    expect([...output().querySelectorAll('.ext-chip')].map(x => x.getAttribute('href'))).toEqual(['https://x.example/1', null])
  })

  it('draws the files of the finding that caused it, under that', async () => {
    await draw(whole({ state: 'delivered', delivery_note: 'the note', delivery_files: [file('notes.txt')], causes: ['f1'], cause_finding: { ...found, task: ID(3) } } as unknown as Partial<TaskDetail>))
    expect(filesIn(output())).toEqual(['notes.txt'])
    expect(filesIn(host.querySelector('[data-cause]'))).toEqual(['found.log'])
  })

  it("of a review: with the intent's tasks not read, says so with a retry, and still names what a finding led to", async () => {
    const f = { id: 'f1', task: ID(1), no: 1, name: 'P1-1', level: 'p1', text: 'it breaks', impact: 'i', places: ['a.rs'], state: 'accepted', decided_note: null, fix_task: ID(2), leads_to: [ID(2), ID(3)] }
    const answer = whole({ kind: 'review', state: 'delivered', findings: [f] } as unknown as Partial<TaskDetail>)
    const retry = vi.fn()
    await draw(answer, { list: undefined, failed: { error: new Error('no'), retry } })
    expect(output().querySelectorAll('[data-became] .chip')).toHaveLength(2)
    await press(host.querySelector('[data-failed] button'))
    expect(retry).toHaveBeenCalledOnce()
    await draw(answer)
    expect(host.querySelector('[data-failed]')).toBeNull()
    expect(output().querySelector('[data-became]')!.textContent).toMatch(/Leads toi14#2 .*i14#3 /)
  })

  it('of a review: a finding picked is named in the address, its conversation left as it is', async () => {
    const f = { id: 'f1', task: ID(1), no: 1, name: 'P1-1', level: 'p1', text: 'it breaks', impact: 'i', places: ['a.rs'], state: 'open', decided_note: null, fix_task: null, leads_to: [] }
    await draw(whole({ kind: 'review', state: 'delivered', findings: [f] } as unknown as Partial<TaskDetail>))
    await press(output().querySelector('[data-problem]'))
    expect(got.went.pop()).toEqual({ ...at, finding: 'f1' })
  })

  it.each(['implement', 'review'] as const)('of %s: reads a long note whole, with the names of its message', async kind => {
    got.message = { message: { text: `the end: ${ID(2)}` }, names: { [ID(2)]: { kind: 'task', name: 'i14#2', title: 'task 2', project: 'p', intent: 'i1', earlier: false } } }
    await draw(whole({ kind, state: 'delivered', delivery: 'm5', delivery_note: 'the beginning', delivery_long: true }))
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

describe('what the user does with it', () => {
  const foot = () => host.querySelector('[data-foot]')
  // What only keeps its room is not there to a user.
  const buttons = (all: ParentNode = foot()!) => [...all.querySelectorAll('button')].filter(b => !b.closest('.invisible'))
  const button = (name: string, all?: ParentNode) => buttons(all).find(b => b.textContent === name)
  const field = () => foot()!.querySelector<HTMLInputElement | HTMLTextAreaElement>('input:not([type=file]), textarea')!
  const write = (text: string) => act(async () => {
    const e = field()
    Object.getOwnPropertyDescriptor(Object.getPrototypeOf(e), 'value')!.set!.call(e, text)
    e.dispatchEvent(new Event('input', { bubbles: true }))
  })
  const pass = (ms: number) => act(() => new Promise(r => setTimeout(r, ms)))
  const dropped = (by: string) => ({ by, at: '2026-11-20T12:00:00Z', why: 'superseded by \u202E#17\nsee there' })
  const said = () => host.querySelector('[data-dropped]')

  it('it is no longer needed: only with why, not before the seconds to take it back, and once', async () => {
    await draw(whole())
    await press(button('No longer needed…')!)
    expect(button('Mark no longer needed')).toHaveProperty('disabled', true)
    await write(' \n ')
    expect(button('Mark no longer needed')).toHaveProperty('disabled', true)
    await write(' superseded ')
    await press(button('Mark no longer needed')!)
    expect(foot()!.textContent).toContain('Not sent yet')
    await press(button('Undo')!)
    await pass(HOLD_MS + 50)
    expect(got.drop).not.toHaveBeenCalled()
    expect(field().value).toBe(' superseded ')
    await press(button('Mark no longer needed')!)
    await pass(HOLD_MS + 50)
    expect(got.drop.mock.calls).toEqual([[ID(1), 'superseded']])
    expect(foot()!.textContent).toContain('Recorded')
    await again(whole({ state: 'dropped', dropped: dropped('user') }))
    expect(said()!.textContent).toMatch(/^You marked it no longer needed, /)
    expect(buttons()).toEqual([])
  }, 15_000)

  it('refused, it says why and keeps the reason; taken away, the form closes', async () => {
    await draw(whole())
    await press(button('No longer needed…')!)
    await write('old')
    got.drop.mockRejectedValue(new Refused(422, { code: 'work.task_over', error: 'task 1 is over' } as never))
    await press(button('Mark no longer needed')!)
    await pass(HOLD_MS + 50)
    expect(foot()!.querySelector('[role="alert"]')).not.toBeNull()
    expect(field().value).toBe('old')
    await press(button('Cancel')!)
    expect(foot()!.querySelector('[role="alert"], input:not([type=file])')).toBeNull()
    expect(button('No longer needed…')).toBeDefined()
  }, 15_000)

  it('an answer that was lost is not said to be no record', async () => {
    await draw(whole())
    await press(button('No longer needed…')!)
    await write('old')
    got.drop.mockRejectedValue(new Unreachable('lost'))
    await press(button('Mark no longer needed')!)
    await pass(HOLD_MS + 50)
    expect(foot()!.querySelector('[role="alert"]')!.textContent).toContain('it may be recorded')
  }, 15_000)

  // W38 and W39, by every state of the task, the intent and its team: an act is offered where its rule takes it.
  const INTENTS: IntentState[] = ['draft', 'delegated', 'done', 'abandoned'], TEAMS: (TeamState | null)[] = ['starting', 'working', 'finished', 'stopped', 'failed', null]
  it.each(['todo', 'doing', 'waiting', 'delivered', 'answered', 'dropped'] as const)('what is offered of one that is %s, by how its intent and team stand', async state => {
    const open = ['todo', 'doing', 'waiting'].includes(state)
    for (const intent of INTENTS) for (const team of TEAMS) {
      act(() => root.render(null))
      await draw(whole({ state, dropped: state === 'dropped' ? dropped('lead') : undefined, ...(state === 'waiting' && { kind: 'gate' as const, subkind: 'test' }) }, NAMES), { intent, team })
      const wanted = open && intent === 'delegated' ? ['Add to what it asks…', ...(team === 'working' ? ['No longer needed…'] : [])] : null
      expect(foot() && [...foot()!.querySelectorAll('button')].map(b => b.textContent), `${intent} ${team}`).toEqual(wanted)
      if (state === 'waiting') expect(host.querySelector('[data-gate-form]') !== null, `${intent}: an answer`).toBe(intent !== 'abandoned')
      if (state === 'waiting' && intent === 'abandoned') expect(output().textContent).toContain('The intent has ended')
    }
  }, 15_000)

  it('dropped by the teamlead: who, when and why, between the head and the input', async () => {
    await draw(whole({ state: 'dropped', dropped: dropped('lead') }, NAMES))
    expect(said()!.textContent).toMatch(/^lead-14 marked it no longer needed, .*superseded by /)
    expect(said()!.textContent).not.toContain('\u202E')
    expect(head().compareDocumentPosition(said()!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
    expect(said()!.compareDocumentPosition(input()) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  })

  it('dropped by the teamlead while it is open: said in the foot, which stays, with nothing to press', async () => {
    await draw(whole(), { lead })
    await again(whole({ state: 'dropped', dropped: dropped('lead') }, NAMES))
    expect(foot()!.contains(said())).toBe(true)
    expect(said()!.textContent).toMatch(/^lead-14 marked it no longer needed, .*superseded by /)
    expect(foot()!.textContent).not.toContain('\u202E')
    expect([buttons(), foot()!.querySelector('a, [tabindex]')]).toEqual([[], null])
  })

  it('an addition: sent as written, drawn at once when it is read; what is empty is not sent', async () => {
    await draw(whole())
    await press(button('Add to what it asks…')!)
    expect(button('Add')).toHaveProperty('disabled', true)
    await write('Keep the old name')
    await press(button('Add')!)
    expect(got.add.mock.calls).toEqual([[ID(1), 'Keep the old name', []]])
    expect(button('Add to what it asks…')).toBeDefined()
    await again(whole({ notes: [{ ...note(1, 'Keep the old name', 'user'), id: 'n9' }] }))
    const li = input().querySelector('li')!
    expect(li.textContent).toMatch(/^You added to what it asks · .*Keep the old name/)
    expect([li.hasAttribute('data-held'), host.querySelector('[data-came-place] [data-came]')]).toEqual([false, null])
  })

  it('an addition refused keeps its text, and says so', async () => {
    await draw(whole())
    await press(button('Add to what it asks…')!)
    await write('Keep the old name')
    got.add.mockRejectedValue(new Refused(422, { code: 'work.task_over', error: 'over' } as never))
    await press(button('Add')!)
    expect(foot()!.querySelector('[role="alert"]')).not.toBeNull()
    expect(field().value).toBe('Keep the old name')
    got.add.mockRejectedValue(new Unreachable('lost'))
    await press(button('Add')!)
    expect(foot()!.querySelector('[role="alert"]')!.textContent).toContain('it may be recorded')
  })

  const file = (name: string) => new File(['x'], name, { type: 'image/png' })
  const attach = (...names: string[]) => act(async () => {
    const e = new Event('drop', { bubbles: true, cancelable: true })
    Object.assign(e, { dataTransfer: { files: names.map(file) } })
    foot()!.querySelector('[data-takes-files]')!.dispatchEvent(e)
  })
  const names = () => [...foot()!.querySelectorAll('[data-files] [data-file]')].length
  const slow = () => {
    let settle!: { ok: () => Promise<void>; no: (e: unknown) => Promise<void> }
    got.add.mockImplementationOnce(() => new Promise((ok, no) => {
      settle = { ok: () => act(async () => ok({ note_made: 'n9' })), no: e => act(async () => no(e)) }
    }))
    return () => settle
  }
  /** The panel closed and opened again, in the same page. */
  const reopen = async () => {
    await draw(whole(), { node: <span /> })
    await draw(whole())
  }

  it('files alone are an addition; neither files nor words are none', async () => {
    await draw(whole())
    await press(button('Add to what it asks…')!)
    await attach('shot.png')
    expect(names()).toBe(1)
    await press(button('Add')!)
    expect(got.add.mock.calls.map(c => [c[0], c[1], c[2].map((f: File) => f.name)])).toEqual([[ID(1), '', ['shot.png']]])
  })

  it('on its way, nothing of it changes and it is not sent twice, also by a panel opened again; then it is gone', async () => {
    await draw(whole())
    await press(button('Add to what it asks…')!)
    await write('Keep the old name')
    await attach('a.png')
    const answer = slow()
    await press(button('Add')!)
    for (const again of [false, true]) {
      if (again) await reopen()
      expect([field().value, field().readOnly, names()]).toEqual(['Keep the old name', true, 1])
      await write('Another')
      await attach('b.png')
      expect([names(), foot()!.querySelector('[data-files] [aria-label^="Remove"]:not(:disabled)')]).toEqual([1, null])
      for (const b of ['Add', 'Cancel', 'Add files']) expect(button(b), b).toHaveProperty('disabled', true)
      await act(async () => foot()!.querySelector('form')!.requestSubmit())
    }
    expect(got.add).toHaveBeenCalledOnce()
    await answer().ok()
    expect(button('Add to what it asks…')).toBeDefined()
    await reopen()
    expect(foot()!.querySelector('textarea')).toBeNull()
    // Its id reached the panel that was opened on the way: drawn at once when it is read.
    await again(whole({ notes: [{ ...note(1, 'Keep the old name', 'user'), id: 'n9' }] }))
    expect(input().querySelector('li')).not.toBeNull()
  })

  it('refused while its panel was closed, it says so when opened again, with the words and the files', async () => {
    await draw(whole())
    await press(button('Add to what it asks…')!)
    await write('Keep the old name')
    await attach('a.png')
    const answer = slow()
    await press(button('Add')!)
    await draw(whole(), { node: <span /> })
    await answer().no(new Refused(422, { code: 'work.task_over', error: 'over' } as never))
    await draw(whole())
    expect([field().value, field().readOnly, names()]).toEqual(['Keep the old name', false, 1])
    expect(foot()!.querySelector('[role="alert"]')).not.toBeNull()
    await press(button('Cancel')!)
    await press(button('Add to what it asks…')!)
    expect([field().value, names(), foot()!.querySelector('[role="alert"]')]).toEqual(['', 0, null])
  })

  // From elsewhere, while the user writes: every way the task takes no more.
  it.each([
    ['delivered', { state: 'delivered' as const }, {}, 'The task is done'],
    ['dropped', { state: 'dropped' as const, dropped: dropped('lead') }, {}, 'The task is no longer needed'],
    ['its intent abandoned', {}, { intent: 'abandoned' as const }, 'The intent has ended'],
  ])('%s: what the user is writing stays, the same field with its focus, says why, and cannot be sent', async (_, task, around, why) => {
    await draw(whole())
    await press(button('Add to what it asks…')!)
    await write('Keep the old name')
    await attach('a.png')
    const mine = field()
    mine.focus()
    await draw(whole(task, NAMES), around)
    await again(whole(task, NAMES))
    expect(field()).toBe(mine)
    expect(document.activeElement).toBe(mine)
    expect([mine.value, mine.readOnly, names()]).toEqual(['Keep the old name', true, 1])
    expect(foot()!.querySelector('[data-late]')!.textContent).toBe(`${why}: this cannot be sent`)
    expect(buttons(foot()!.querySelector('form')!).map(b => b.textContent).filter(t => t)).toEqual(['Copy the text', 'Discard'])
    await act(async () => foot()!.querySelector('form')!.requestSubmit())
    expect(got.add).not.toHaveBeenCalled()
    // Opened again it is still there, until it is discarded.
    await draw(whole(), { node: <span /> })
    await draw(whole(task, NAMES), around)
    expect(field().value).toBe('Keep the old name')
    await press(button('Discard')!)
    expect(foot()!.querySelector('textarea')).toBeNull()
  })

  it.each([
    ['delivered', { state: 'delivered' as const }, {}],
    ['its team stopped', {}, { team: 'stopped' as const }],
    ['dropped by the teamlead', { state: 'dropped' as const, dropped: dropped('lead') }, {}],
  ])('%s: the reason being written stays, and one not sent yet is taken back', async (_, task, around) => {
    await draw(whole())
    await press(button('No longer needed…')!)
    await write('superseded')
    const mine = field()
    await draw(whole(task, NAMES), around)
    await again(whole(task, NAMES))
    expect(field()).toBe(mine)
    expect([mine.value, mine.readOnly, button('Mark no longer needed'), button('Discard') !== undefined]).toEqual(['superseded', true, undefined, true])
    expect(foot()!.textContent).toMatch(/this cannot be sent|lead-14 marked it no longer needed/)
    act(() => root.render(null))
    await draw(whole())
    await press(button('No longer needed…')!)
    await write('superseded')
    await press(button('Mark no longer needed')!)
    await draw(whole(task, NAMES), around)
    await again(whole(task, NAMES))
    await pass(HOLD_MS + 50)
    expect(got.drop).not.toHaveBeenCalled()
    expect([field().value, field().readOnly]).toEqual(['superseded', true])
  }, 15_000)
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
    expect(got.went.pop()).toEqual({ kind: 'intent', project: 'p', intent: 'i1', view: 'flow' })
  })

  it('closed, by ✕ or Esc, it unpicks the task and stays on the flow', async () => {
    await draw(whole())
    await press(host.querySelector('[data-close]'))
    act(() => void document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })))
    expect(got.went).toHaveLength(2)
    for (const a of got.went) expect(a).toEqual({ kind: 'intent', project: 'p', intent: 'i1', view: 'flow' })
  })
})
