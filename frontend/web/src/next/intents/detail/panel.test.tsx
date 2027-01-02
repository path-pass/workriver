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
import { LiveContext } from '../../api/useLive'
import type { Agent, Commit, Decider, IntentState, Line, LineCode, MachineLink, OutputVersion, TaskDetail, TaskOne, TaskRow, TeamState } from '../../api/wire'
import type { Address } from '../../app/address'
import { ShowConversation } from '../../app/showConversation'
import { SharedNeeds, type AllNeeds } from '../../attention/shared'
import { SharedAgents } from '../../chat/agents'
import { looseOf, type Commits } from '../commits'
import { looseNodes } from '../nodes'
import { AnswersContext, HOLD_MS, useAnswers } from './answers'
import { DecisionsContext, useDecisions } from './decisions'
import { GateDraftsContext } from './drafts'
import { LoosePanel } from './Loose'
import { TaskPanel } from './Panel'
;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const got = vi.hoisted(() => ({ task: undefined as unknown, message: undefined as unknown, output: undefined as unknown, asked: [] as string[], cards: {} as Record<string, unknown>, went: [] as unknown[], drop: vi.fn(), add: vi.fn(), link: vi.fn(), unlink: vi.fn(), commits: undefined as unknown, read: [] as string[], code: undefined as unknown }))
vi.mock('../../api/calls', () => ({
  lineCommits: async (line: string) => {
    got.read.push(line)
    return got.commits
  },
  lineCode: async () => {
    if (got.code instanceof Error) throw got.code
    return got.code
  },
  linkCommit: got.link,
  unlinkCommit: got.unlink,
  task: async (id: string) => {
    got.asked.push(id)
    return row(6, { kind: 'gate', subkind: 'decide' })
  },
  taskWhole: async () => {
    if (got.task instanceof Error) throw got.task
    return got.task
  },
  message: async (id: string) => {
    if (got.message instanceof Error) throw got.message
    return got.cards[id] ?? got.message
  },
  outputWhole: async (id: string) => {
    got.asked.push(id)
    if (got.output instanceof Error) throw got.output
    return got.output
  },
}))
vi.mock('../../api/conversation', () => ({ answerGate: () => Promise.reject(new Unreachable('lost')), dropTask: got.drop, addToTask: got.add }))
vi.mock('../../app/route', () => ({ useLedTo: () => {}, go: (a: unknown) => got.went.push(a), goToView: (a: unknown) => got.went.push(a), goToTask: (project: string, t: { id: string; intent: string }) => got.went.push({ kind: 'intent', project, intent: t.intent, task: t.id }) }))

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
const line = { id: 'l1', repository: 'r1', branch: 'feat/a', base: 'main', title: 'a', state: 'open' } as Line
/** The output numbered `doc`, of the task `n`. */
const version = (doc: number, n = 1, o: Partial<OutputVersion> = {}): OutputVersion => ({ id: `o${doc}`, doc, version: 1, title: `task ${n}`, task: ID(n), task_no: n, gate: false, ...o })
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
  got.asked.splice(0)
  got.drop.mockReset().mockResolvedValue({})
  got.add.mockReset().mockResolvedValue({ note_made: 'n9' })
  show.mockClear()
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})
const settle = () => act(async () => await new Promise(r => setTimeout(r, 0)))
async function draw(answer: unknown, { agent = worker(), lead: leads = lead as Agent | undefined, read = true, decider = 'teamlead' as Decider, approvals = [] as unknown[], node = undefined as ReactNode, list = rows as TaskRow[] | undefined, failed = undefined as { error: unknown; retry: () => void } | undefined, intent = 'delegated' as IntentState, team = 'working' as TeamState | null, commits = new Map([['l1', { items: [], more: false }]]) as Commits | undefined, on = line, lines = undefined as Line[] | undefined, unread = false } = {}) {
  got.task = answer
  const agents = { byId: read ? new Map([agent, ...(leads ? [leads] : [])].map(a => [a.id, a])) : undefined, error: undefined, retry: () => {} }
  const needs = { data: { approvals } as unknown as AllNeeds, error: undefined, retry: () => {} }
  await act(async () =>
    root.render(
      <TooltipProvider>
        <LiveContext.Provider value={live}>
          <SharedAgents.Provider value={{ project: 'p', intent: 'i1', agents }}>
            <SharedNeeds.Provider value={needs}>
              <ShowConversation.Provider value={show}><Answered>{node ?? <TaskPanel key={live as never} address={at} task={ID(1)} intentNo={14} decider={decider} intent={intent} team={team ?? undefined} lines={lines ?? [on]} rows={failed || unread ? undefined : list} commits={commits} failed={failed} narrow={false} />}</Answered></ShowConversation.Provider>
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
/** The words of `e`, without those that only keep their room. */
const seen = (e: Element) => {
  const copy = e.cloneNode(true) as Element
  copy.querySelectorAll('.invisible').forEach(x => x.remove())
  return copy.textContent
}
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

  it('with what it runs in the background then, in the words of its line and the panel\'s form of the time', async () => {
    await draw(whole(), { agent: worker({ state: 'idle', state_since_ms: 1_000, background: { text: 'Wait five\u202e seconds', count: 2 } }) })
    const since = new Intl.DateTimeFormat('en', { dateStyle: 'medium', timeStyle: 'short' }).format(1_000)
    const says = host.querySelector('[data-waits] span')!
    expect(says.textContent).toBe(`idle since ${since} · 2 background commands running, first: “\u2068Wait five⟨U+202E⟩ seconds\u2069”`)
    expect(says.getAttribute('title')).toBe(says.textContent)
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
})

describe('a gate it waits on', () => {
  const gate = (n: number, state: TaskRow['state']) => ({ ...rows[0]!, id: ID(n), no: n, kind: 'gate', state, after: [] }) as TaskRow
  const says = () => host.querySelector('[data-waits]')!.textContent

  it('is named beside since when its agent is idle would be, and opens its panel', async () => {
    const list = [...rows.filter(r => ![ID(7), ID(8), ID(9)].includes(r.id)), gate(7, 'waiting'), gate(8, 'waiting'), gate(9, 'answered')]
    await draw(whole({ after: [ID(7), ID(8), ID(9)] }), { list, agent: worker({ state: 'idle', background: { text: 'x', count: 1 } }) })
    expect(says()).toBe('waiting for you: i14#7i14#8')
    await press(host.querySelectorAll('[data-waits] button')[1]!)
    expect(got.went.pop()).toMatchObject({ kind: 'intent', intent: 'i1', task: ID(8) })
  })

  it('says nothing of one that is over', async () => {
    await draw(whole({ after: [ID(7)] }), { list: [...rows, gate(7, 'answered')] })
    expect(says()).toBe('')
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

  it('a gate shows what it asks about, each a link to its text, waiting and once answered; about none, it says nothing of it', async () => {
    const gate = { kind: 'gate', agent: null, given: [{ id: 'o1', used: 'input', output: version(1, 2) }, { id: 'o2', used: 'input', output: version(2, 3) }] } as unknown as Partial<TaskDetail>
    await draw(whole({ ...gate, state: 'todo' }))
    for (const state of ['todo', 'waiting', 'answered'] as const) {
      await again(whole({ ...gate, state }))
      expect(input().querySelector('[data-given]')!.textContent).toBe('What this asks aboutd1 v1 task 2d2 v1 task 3')
      await again(whole({ ...gate, state, given: undefined }))
      expect(input().querySelector('[data-given]')).toBeNull()
    }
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
    expect(seen(output())).toBe(`Output${said}`)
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

  const gate = (o: object) => whole({ kind: 'gate', agent: null, ...o } as never)
  /** Answered here with no reply, and found `over` by the read after it. */
  const lost = async (over: object) => {
    vi.spyOn(console, 'warn').mockImplementation(() => {})
    await draw(gate({ state: 'waiting', answers: [] }))
    vi.useFakeTimers()
    try {
      got.task = gate(over)
      for (const press of ['[role=radio]', '[type=submit]']) await act(async () => host.querySelector<HTMLButtonElement>(`[data-gate-form] ${press}`)!.click())
      await act(async () => await vi.advanceTimersByTimeAsync(HOLD_MS))
    } finally {
      vi.useRealTimers()
    }
  }
  const given = (o: object) => ({ id: 'a9', task: ID(1), result: 'problem', text: 'seen by another', at: '2026-11-20T10:00:00Z', progress: 'confirmed', reason: null, files: [{ id: 'f9', name: 'theirs.txt', mime: 'text/plain', size: 4 }], ...o })
  it.each([
    ['answered elsewhere', { state: 'answered', answers: [given({})] }, 'theirs.txt'],
    ['answered with the same words and other files', { state: 'answered', answers: [given({ result: 'done', text: null })] }, 'theirs.txt'],
    ['dropped', { state: 'dropped', answers: [] }, null],
  ])('a gate found %s after an answer no reply came for is drawn as it is, before the panel reads it again and after', async (_, over, file) => {
    await lost(over)
    const drawn = () => {
      // What was sent from here is kept under it, to read.
      expect([host.querySelector<HTMLTextAreaElement>('[data-gate-form] textarea')!.readOnly, host.querySelector('[data-sent]'), head().hasAttribute('data-you')]).toEqual([true, null, false])
      expect([...output().querySelectorAll('[data-answer]')].map(a => [a.getAttribute('data-answer'), a.textContent!.includes('theirs.txt')])).toEqual(file ? [['confirmed', true]] : [])
    }
    drawn()
    // A read of the panel that was on its way since before still says waiting: it is the older one.
    await again(gate({ state: 'waiting', answers: [] }))
    drawn()
    await again(gate(over))
    drawn()
  })

  it.each([
    ['answered', { state: 'answered', answers: [given({})] }, 'delegated', 1],
    ['dropped', { state: 'dropped', answers: [] }, 'delegated', 0],
    ['dropped, and its intent ended', { state: 'dropped', answers: [] }, 'abandoned', 0],
  ] as const)('"Discard" at a gate found %s, before the panel has read that: what was written goes, and no form comes back', async (_, over, intent, answers) => {
    await lost(over)
    const waiting = gate({ state: 'waiting', answers: [] })
    await draw(waiting, { intent })
    await press([...host.querySelectorAll('[data-gate-form] button')].find(b => b.textContent === 'Discard')!)
    const drawn = () => expect([host.querySelector('[data-gate-form]'), host.querySelectorAll('[data-answer]').length, head().hasAttribute('data-you')]).toEqual([null, answers, false])
    drawn()
    await again(waiting)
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
    expect(seen(output())).toMatch(/^OutputP11P1-1it breaksAccepted by the teamlead· Leads toi14#2 .*i14#3 .*P31P3-1it breaks.*The teamlead decidesthe notenpm test3 passed$/)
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

  const shown = () => document.querySelector('[data-viewer]')
  const link = () => host.querySelector('[data-output]')!

  it.each(['implement', 'design', 'research', 'review'] as const)('of %s: a short delivery stands there under its number, and nothing more is read', async kind => {
    await draw(whole({ kind, state: 'delivered', delivery: 'm5', delivery_note: 'All of it.', output: version(3) }))
    expect(output().textContent).toContain('d3 v1 task 1All of it.')
    expect(got.asked).toEqual([])
  })

  it.each(['implement', 'design', 'research', 'review'] as const)('of %s: a long delivery is its number and title, read whole when opened, with the names in it', async kind => {
    got.output = { output: version(3), text: `the end: ${ID(2)}\n\n<b>raw</b>`, files: [], names: { [ID(2)]: { kind: 'task', name: 'i14#2', title: 'task 2', project: 'p', intent: 'i1', earlier: false } } }
    await draw(whole({ kind, state: 'delivered', delivery: 'm5', delivery_note: 'the beginning', delivery_long: true, output: version(3) }))
    expect(link().textContent).toBe('d3 v1 task 1')
    expect(output().textContent).not.toContain('the beginning')
    expect(got.asked).toEqual([])
    await press(link())
    await settle()
    expect(got.asked).toEqual(['o3'])
    expect(shown()!.textContent).toContain('the end: i14#2 task 2')
    expect([...shown()!.querySelectorAll('code')].map(c => c.textContent)).toEqual(['<b>', '</b>'])
    // A way out of it closes it: what it leads to is under it.
    await press(shown()!.querySelector('[data-chip="task"]')!)
    expect(got.went.pop()).toMatchObject({ task: ID(2) })
    expect(shown()).toBeNull()
  })

  // A press gives no focus in every browser: the link is given it, and has it back.
  const close: [string, () => void][] = [
    ['its button', () => shown()!.querySelector<HTMLElement>('[data-slot="dialog-close"], button[aria-label="Close"]')!.click()],
    ['Escape', () => document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))],
  ]
  it.each(close)('closed by %s, the window gives the focus back to the link that opened it', async (_, shut) => {
    got.output = { output: version(3), text: 'x', files: [] }
    await draw(whole({ state: 'delivered', delivery: 'm5', delivery_note: 'x', output: version(3) }))
    await press(link())
    await settle()
    expect(shown()!.contains(document.activeElement)).toBe(true)
    act(shut)
    await settle()
    expect(shown()).toBeNull()
    expect(document.activeElement).toBe(link())
  })

  it('left for what a chip in it leads to, the window gives the focus to nothing', async () => {
    got.output = { output: version(3), text: ID(2), files: [], names: { [ID(2)]: { kind: 'task', name: 'i14#2', title: 'task 2', project: 'p', intent: 'i1', earlier: false } } }
    await draw(whole({ state: 'delivered', delivery: 'm5', delivery_note: 'x', output: version(3) }))
    await press(link())
    await settle()
    await press(shown()!.querySelector('[data-chip="task"]')!)
    await settle()
    expect(shown()).toBeNull()
    expect(document.activeElement).not.toBe(link())
  })

  it('the number alone is in the font of code, on the link and on the window', async () => {
    got.output = { output: version(3), text: 'x', files: [] }
    await draw(whole({ state: 'delivered', delivery: 'm5', delivery_note: 'x', output: version(3) }))
    await press(link())
    for (const e of [link(), shown()!.querySelector('[data-slot="dialog-title"]')!]) {
      expect(e.textContent).toBe('d3 v1 task 1')
      expect(e.className).not.toContain('font-mono')
      expect([...e.querySelectorAll('.font-mono')].map(x => x.textContent)).toEqual(['d3 v1'])
    }
  })

  it('the versions a task was given are links, what a review is of apart, with a newer one beside; with none it says so', async () => {
    const [one, two] = [version(1, 2), version(2, 3)]
    const newer = { ...version(1, 4), id: 'o9', version: 3 }
    const given = [{ id: one.id, used: 'review', output: one }, { id: two.id, used: 'input', output: two, newer }]
    const said = () => [...input().querySelectorAll('[data-given]')].map(e => e.textContent)
    await draw(whole())
    for (const kind of ['implement', 'review', 'design', 'tests'] as const) {
      await again(whole({ kind, given } as unknown as Partial<TaskDetail>))
      expect(said()).toEqual([...(kind === 'review' || kind === 'tests' ? ['What it reviewsd1 v1 task 2'] : []), 'Outputs it was givend2 v1 task 3 · v3 exists'])
      await again(whole({ kind }))
      expect(said()).toEqual(['Given no output: the text alone.'])
    }
    await again(whole({ kind: 'review', given: given.slice(0, 1) } as unknown as Partial<TaskDetail>))
    expect(said()).toEqual(['What it reviewsd1 v1 task 2'])
    await again(whole({ kind: 'implement', given } as unknown as Partial<TaskDetail>))
    const [its, latest] = [...input().querySelectorAll('[data-given] [data-output]')]
    got.asked = []
    for (const [e, title] of [[its!, 'd2 v1 task 3'], [latest!, 'd1 v3 task 4']] as const) {
      await press(e)
      expect(shown()!.querySelector('[data-slot="dialog-title"]')!.textContent).toBe(title)
      await press(shown()!.querySelector('[data-slot="dialog-close"]') ?? shown()!.querySelector('button')!)
      await settle()
    }
    expect(got.asked).toEqual([two.id, 'o9'])
  })

  it('a window opened at a newer version stays at it when the next one comes, which it offers in its head; only a press changes it', async () => {
    const newer = (version_: number) => ({ ...version(1, 3), id: `v${version_}`, version: version_, title: `take ${version_}` })
    const given = (n: number) => whole({ given: [{ id: 'g1', used: 'input', output: version(1, 2), newer: newer(n) }] } as unknown as Partial<TaskDetail>)
    got.output = { output: newer(2), text: 'the second', files: [] }
    await draw(given(2))
    got.asked = []
    await press(input().querySelectorAll('[data-output]')[1]!)
    await settle()
    const head = () => shown()!.querySelector('[data-slot="dialog-title"]')!.textContent
    const next = () => shown()!.querySelector<HTMLElement>('[data-next-version]')!
    expect([head(), next().className.includes('invisible')]).toEqual(['d1 v2 take 2', true])
    await again(given(3))
    await settle()
    expect(input().querySelector('[data-given]')!.textContent).toContain('v3 exists')
    expect([head(), shown()!.textContent!.includes('the second'), got.asked]).toEqual(['d1 v2 take 2', true, ['v2']])
    expect([next().textContent, next().getAttribute('aria-label'), next().className.includes('invisible')]).toEqual(['v3', 'v3 exists', false])
    got.output = { output: newer(3), text: 'the third', files: [] }
    await press(next())
    await settle()
    expect([head(), shown()!.textContent!.includes('the third'), got.asked, next().className.includes('invisible')]).toEqual(['d1 v3 take 3', true, ['v2', 'v3'], true])
    expect(document.activeElement, 'the button is gone, the focus is not').toBe(shown())
  })

  it.each(['implement', 'design', 'research', 'review', 'tests'] as const)('of %s: each document of one delivery has its line and what it was made from, a short one its text, a long one only its link', async kind => {
    const base = { id: 'o0', version: 1, title: 'the first' }
    const more = [
      { output: { ...version(1), version: 2, base }, text: 'the beginning', long: true, files: [] },
      { output: version(5), text: 'Why so.', long: false, files: [{ id: 'f1', name: 'flow.txt', size: 6, mime: 'text/plain' }] },
    ] as unknown as TaskDetail['more']
    await draw(whole({ kind, state: 'delivered', delivery: 'm5', delivery_note: 'All of it.', output: version(3), more }))
    const lines = () => [...output().querySelectorAll('[data-handed]')]
    expect(lines().map(e => e.textContent!.replace(/flow\.txt.*/, 'flow.txt'))).toEqual(['d3 v1 task 1All of it.', 'd1 v2 task 1 · based on d1 v1', 'd5 v1 task 1Why so.flow.txt'])
    got.output = { output: { ...version(1), id: 'o0' }, text: 'as it was', files: [] }
    await press(lines()[1]!.querySelectorAll('[data-output]')[1]!)
    await settle()
    expect(got.asked).toEqual(['o0'])
    expect(shown()!.querySelector('[data-slot="dialog-title"]')!.textContent).toBe('d1 v1 the first')
    // One alone, made from another.
    await again(whole({ kind, state: 'delivered', delivery: 'm5', delivery_note: 'x', output: { ...version(1), version: 2, base } }))
    expect(lines().map(e => e.textContent)).toEqual(['d1 v2 task 1 · based on d1 v1x'])
  })

  it('what a task is to change is read as what it was given', async () => {
    const given = [{ id: 'o1', used: 'revise', output: version(1, 2), newer: { ...version(1, 4), id: 'o9', version: 2 } }]
    await draw(whole({ kind: 'design', given } as unknown as Partial<TaskDetail>))
    expect(input().querySelector('[data-given]')!.textContent).toBe('Outputs it was givend1 v1 task 2 · v2 exists')
  })

  it('one that cannot be read says so in the window it opened, and is read again there', async () => {
    got.output = new Refused(500, { code: 'x', message: 'broken' } as never)
    await draw(whole({ kind: 'gate', state: 'waiting', agent: null, given: [{ id: 'o1', used: 'input', output: version(1, 2) }] } as unknown as Partial<TaskDetail>))
    // Not opened, or not read, it keeps nobody from answering.
    await press(output().querySelector('[role=radio]')!)
    const submit = () => output().querySelector<HTMLButtonElement>('[type=submit]')!
    expect(submit().disabled).toBe(false)
    await press(link())
    await settle()
    expect(shown()!.querySelector('[data-failed]')!.textContent).toContain('broken')
    expect(submit().disabled).toBe(false)
    got.output = { output: version(1, 2), text: 'Tokens in the keychain', files: [] }
    await press(shown()!.querySelector('[data-failed] button')!)
    await settle()
    expect(shown()!.textContent).toContain('Tokens in the keychain')
    expect(got.asked).toEqual(['o1', 'o1'])
  })

  const said = (o: object) => ({ output: version(2, 1, { gate: true, task_no: 6 }), files: [], ...o })
  it.each([true, false])('an answer given to another task uses the original gate’s words, even while the list is loading (%s)', async unread => {
    const output = version(2, 6, { gate: true })
    got.output = { output, answer: { result: 'problem' }, text: 'New colours', files: [] }
    await draw(whole({ kind: 'gate', subkind: 'deploy', state: 'waiting', agent: null, given: [{ id: output.id, used: 'input', output }] }), { unread, list: [row(6, { kind: 'gate', subkind: 'decide' })] })
    await press(input().querySelector('[data-given] [data-output]')!)
    await settle()
    expect(shown()!.querySelector('[data-output-body]')!.textContent).toBe('ResultNeeds changesYour wordsNew colours')
    expect(got.asked).toEqual(unread ? [output.id, ID(6)] : [output.id])
  })

  it.each([
    ['an option picked, with words', { answer: { result: 'answered', picked: 'a', option: 'Use *the* keychain' }, text: 'Only on macOS' }, 'ResultAnswerOption picked (an agent’s words)Use *the* keychainYour wordsOnly on macOS'],
    ['None of these', { answer: { result: 'answered', picked: 'other' }, text: 'Neither' }, 'ResultAnswerOption pickedNone of theseYour wordsNeither'],
    ['confirmed, no word', { answer: { result: 'done' } }, 'ResultOKYou wrote nothing with it.'],
    ['a problem', { answer: { result: 'problem' }, text: 'It broke' }, 'ResultNeeds changesYour wordsIt broke'],
  ])('an answer to a gate comes in its parts, each said whose it is: %s', async (_, o, words) => {
    got.output = said(o)
    await draw(whole({ kind: 'gate', subkind: 'test', state: 'answered', agent: null, output: version(2, 1, { gate: true, task_no: 6 }), answers: [{ id: 'm6', result: 'done', text: null, at: '2026-11-20T12:00:00Z', files: [] }] } as unknown as Partial<TaskDetail>))
    expect(link().textContent).toBe('d2 v1 Your answer to gate #6: task 1')
    await press(link())
    await settle()
    expect(shown()!.querySelector('[data-output-body]')!.textContent).toBe(words)
  })
})

// Its upper part is workriver's record, and says only what that knows; the teamlead's text is set apart from it (page.md 5.1a).
describe('a merge gate', () => {
  const sha = (c: string) => c.repeat(40)
  const [asked, before] = [sha('b'), sha('c')]
  const commit = (hash: string, subject = `subject ${hash[0]}`): Commit => ({ hash, subject, author: 'a', date: '', task: null })
  const shows = (o: object = {}) => ({ implementations: [], reviews: [], findings: { open: 0, accepted: 0, rejected: 0, deferred: 0, unhandled: 0 }, ...o })
  const gate = (merge: object = {}, o: object = {}) =>
    whole({ kind: 'gate', subkind: 'merge', state: 'waiting', agent: null, text: 'I recommend: yes, because', reviewed_sha: asked, merge: { branch: 'feat/a', base: 'main', repository: 'shop-server', dropped: false, shows: shows(), ...merge }, ...o } as unknown as Partial<TaskDetail>)
  /** What the flow read of the line's copy: the newest first. */
  const copy = (items: Commit[], o: object = {}): Commits => new Map([['l1', { items, more: false, to: items[0]?.hash, pair: 'p1', ...o }]]) as Commits
  const held = (o: object = {}): LineCode => ({ line: 'l1', copy: { state: 'held', pair: 'p1', current: true }, machine: { id: 'm', name: 'nas', link: { state: 'connected' } }, ...o }) as LineCode
  const refused = (code: string): Commits => new Map([['l1', { error: new Refused(422, { kind: 'invalid', code, message: code } as never) }]])
  const facts = () => host.querySelector('[data-merge-facts]')!
  const fact = (k: string) => facts().querySelector(`[data-fact="${k}"]`)
  const sentence = () => seen(fact('commit')!.querySelector('[data-copy]')!)
  const since = () => seen(fact('before')!.querySelector('[data-since]')!)
  const links = (k: string) => [...fact(k)!.querySelectorAll('button[data-commit-link]')].map(b => b.textContent)
  const radio = (k: number) => host.querySelectorAll<HTMLButtonElement>('[data-gate-form] [role=radio]')[k]!
  const HEAD = 'the head of its branch, as last copied', NOT = 'could not be verified in the copy', NONE = 'The commits between them cannot be shown.'
  beforeEach(() => { got.code = held() })

  it('has from records alone what it is about, and under that, as the teamlead’s, what the teamlead wrote', async () => {
    await draw(gate(), { commits: copy([commit(asked)]) })
    expect(head().textContent).toBe('Merge · Waiting for you')
    expect(head().querySelector('svg')!.classList).toContain('lucide-git-merge')
    expect(fact('merge')!.textContent).toBe('feat/a into main (shop-server)')
    expect(fact('commit')!.textContent).toContain(asked)
    expect(fact('before')).toBeNull()
    expect(facts().textContent).not.toContain('I recommend')
    const lead = input().querySelector('[data-of-lead]')!
    expect(lead.textContent).toBe('The teamlead’sI recommend: yes, because')
    expect(facts().compareDocumentPosition(lead) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  })

  it.each<[string, Parameters<typeof draw>[1], unknown]>([
    ['the intent was read before the line got its base', { on: { ...line, branch: 'feat/old', base: 'staging' } }, held()],
    ['the intent was read before the line was made', { lines: [] }, held()],
    ['the intent’s tasks are not read', { lines: [], unread: true }, held()],
    ['the intent’s tasks could not be read', { lines: [], failed: { error: new Unreachable('lost'), retry: () => {} } }, held()],
    ['the code could not be read', {}, new Unreachable('lost')],
  ])('what the user says yes to is the gate’s own read: %s', async (_, o, code) => {
    got.code = code
    await draw(gate(), o)
    expect(fact('merge')!.textContent).toBe('feat/a into main (shop-server)')
    expect(fact('commit')!.textContent).toContain(asked)
    expect(host.querySelector('[data-gate-form] label')!.textContent).toContain('exactly this commit into main,')
    expect(host.textContent).not.toMatch(/staging|feat\/old/)
  })

  it('a copy that does not answer keeps it back two seconds at most', async () => {
    got.code = new Promise(() => {})
    await draw(gate(), { commits: undefined })
    expect(host.querySelector('[data-merge-facts]')).toBeNull()
    await act(() => new Promise(r => setTimeout(r, 2050)))
    expect(fact('merge')!.textContent).toBe('feat/a into main (shop-server)')
    expect(sentence()).toBe(NOT)
  })

  it('the teamlead’s text, and what was added to it, are whole: nothing to unfold before the yes; another gate’s is cut as before', async () => {
    const text = [...Array.from({ length: 30 }, (_, k) => `Paragraph ${k}.`), 'The last one: what can go wrong.'].join('\n\n')
    const asks = { text, notes: [note(0, text)] }
    await draw(gate({}, asks), { commits: copy([commit(asked)]) })
    expect(input().querySelector('[data-of-lead]')!.textContent).toContain('The last one: what can go wrong.')
    expect(input().querySelector('ul[aria-label="Added to what it asks"]')!.textContent).toContain('The last one: what can go wrong.')
    expect(input().querySelector('.prose-fold')).toBeNull()
    act(() => root.render(null))
    await draw(gate({}, { ...asks, subkind: 'test', merge: undefined }))
    expect(input().querySelectorAll('.prose-fold')).toHaveLength(2)
  })

  it('its checks are the teamlead’s: in that part, whole, above the answer, and one that comes while it is open waits with the additions; another gate’s stay under its form', async () => {
    const check = (id: string, command: string) => ({ id, task: ID(1), by: 'lead', command, result: 'green', outcome: 'passed' })
    const one = check('e1', `workriver: whole suite ${'of this commit '.repeat(20)}`), o = { notes: [note(0, 'see the pull request')] }
    await draw(gate({}, { ...o, evidence: [one] } as never), { commits: copy([commit(asked)]) })
    const lead = input().querySelector('[data-of-lead]')!
    expect(lead.querySelector('.check')!.textContent).toBe(`Passed${one.command}green`)
    expect([lead.querySelector('.truncate'), output().querySelector('.check')]).toEqual([null, null])
    await again(gate({}, { ...o, evidence: [one, check('e2', 'a second')] } as never))
    expect([...lead.querySelectorAll('.check')].map(c => c.hasAttribute('data-held'))).toEqual([false, true])
    expect(input().querySelector('[data-came]')!.textContent).toBe('1 new addition')
    await press(input().querySelector('[data-came]'))
    expect(input().querySelectorAll('[data-held], [data-came]')).toHaveLength(0)
    act(() => root.render(null))
    await draw(gate({}, { subkind: 'test', merge: undefined, evidence: [one] } as never))
    expect([input().querySelector('.check'), output().querySelectorAll('.check').length]).toEqual([null, 1])
  })

  it('the first check to come waits with its list, as the first addition does: where the answer is under it, and with several causes at any width', async () => {
    const cause = (n: number) => ({ id: `f${n}`, task: ID(3), no: n, name: `P2-${n}`, level: 'p2', text: 'Read twice', impact: 'i', places: ['a.rs'], state: 'accepted', decided_note: null, notes: [] })
    const one = { id: 'e1', task: ID(1), by: 'lead', command: 'npm test', result: 'green', outcome: 'passed' }
    for (const [causes, wide] of [[[cause(1)], true], [[cause(1), cause(2)], false]] as const) {
      const of = (evidence: object[]) => gate({}, { evidence, causes: causes.map(c => c.id), cause_findings: causes } as never)
      await draw(of([]), { commits: copy([commit(asked)]) })
      await again(of([one]))
      const list = input().querySelector('[data-of-lead] ul')!
      for (const e of [list, list.querySelector('li')!]) expect([e.classList.contains('hidden'), e.classList.contains('@min-[560px]/task:flex')]).toEqual([true, wide])
      await press(input().querySelector('[data-came]'))
      for (const e of [list, list.querySelector('li')!]) expect(e.classList.contains('hidden')).toBe(false)
      act(() => root.render(null))
    }
  })

  it('while it waits the user is not offered to call it no longer needed: a no is there for it', async () => {
    const drop = () => [...host.querySelectorAll('[data-foot] button')].map(b => b.textContent).includes('No longer needed')
    for (const [o, offered] of [[{}, false], [{ state: 'todo' }, true], [{ subkind: 'test', merge: undefined }, true]] as const) {
      await draw(gate({}, o as Partial<TaskDetail>), { commits: copy([commit(asked)]) })
      expect(drop(), JSON.stringify(o)).toBe(offered)
      act(() => root.render(null))
    }
    // What was begun before it waited is there, and is not sent.
    await draw(gate({}, { state: 'todo' }), { commits: copy([commit(asked)]) })
    await press([...host.querySelectorAll('[data-foot] button')].find(b => b.textContent === 'No longer needed')!)
    await again(gate())
    expect(host.querySelector('[data-foot] [data-late="merge"]')!.textContent).toBe('It waits for your yes or no: this cannot be sent')
    expect(host.querySelector<HTMLInputElement>('[data-foot] input:not([type=file])')!.readOnly).toBe(true)
  })

  const cut = { machine: { id: 'm', name: 'nas', link: { state: 'cut_off', since_ms: 0 } } }
  const failed = { failed: { kind: 'timed_out', machine: 'nas' } }
  it.each<[string, Commits | undefined, unknown, string, boolean]>([
    ['the head', copy([commit(asked), commit(before)]), held(), HEAD, true],
    ['not the head, and listed', copy([commit(before), commit(asked)]), held(), `the head last copied is another: ${before}`, true],
    ['not listed', copy([commit(before)]), held(), `the head last copied is another: ${before}`, false],
    // What was copied before the machine went, or before a copy failed, is still what was last copied.
    ['its machine away', copy([commit(asked)]), held(cut), HEAD, true],
    ['the last copy failed', copy([commit(asked)]), held(failed), HEAD, true],
    ['its machine away, nothing copied', refused('diff.not_arrived'), held({ ...cut, copy: { state: 'none' } }), NOT, false],
    ['a copy that cannot be read', refused('diff.unreadable'), held({ copy: { state: 'unreadable' } }), NOT, false],
    // The line has another branch or base since: what was read is not of the line as it is now.
    ['a copy of another branch or base', copy([commit(asked)]), held({ copy: { state: 'held', pair: 'p1', current: false } }), NOT, false],
    ['another copy than the one read', copy([commit(asked)]), held({ copy: { state: 'held', pair: 'p2', current: true } }), NOT, false],
    ['what there is not read', copy([commit(asked)]), new Unreachable('lost'), NOT, false],
  ])('of its commit says what the copy knows: %s', async (_, commits, code, words, linked) => {
    got.code = code
    await draw(gate(), { commits })
    expect(sentence()).toBe(words)
    expect(links('commit')).toEqual(linked ? [asked] : [])
  })

  it('a line that has ended is read by the panel itself', async () => {
    got.commits = { commits: [commit(asked)], more_commits: false, to: asked, pair: 'p1' }
    await draw(gate({}, { state: 'answered' }), { on: { ...line, state: 'closed' }, commits: new Map() })
    expect(sentence()).toBe(HEAD)
  })

  const yes = { before: { gate: ID(2), no: 2, commit: before } }
  it('an earlier yes: to which commit, in which gate, and the commits since, the oldest first, each a link to its code', async () => {
    await draw(gate(yes), { commits: copy([commit(asked), commit(sha('d')), commit(before), commit(sha('e'))]) })
    expect(fact('before')!.textContent).toMatch(/^You said yes to cccccccc in i14#2\./)
    expect(since()).toBe('Since then, 2 commits:')
    expect(links('before')).toEqual(['cccccccc', 'dddddddd', 'bbbbbbbb'])
    expect([...fact('before')!.querySelectorAll('li')].map(l => l.textContent)).toEqual(['dddddddd subject d', 'bbbbbbbb subject b'])
    await press(fact('before')!.querySelectorAll('button[data-commit-link]')[1]!)
    expect(got.went).toEqual([{ kind: 'intent', project: 'p', intent: 'i1', view: 'code', line: 'l1', commit: sha('d') }])
  })

  it.each<[string, Commits, string[]]>([
    ['rebased: the earlier one is not listed', copy([commit(asked), commit(sha('d'))]), []],
    ['this one is not listed', copy([commit(sha('d')), commit(before)]), ['cccccccc']],
    ['in the other order', copy([commit(before), commit(asked)]), ['cccccccc']],
    ['no copy', refused('diff.not_arrived'), []],
  ])('the commits since are shown only when the copy lists both, in order: %s', async (_, commits, linked) => {
    await draw(gate(yes), { commits })
    expect(since()).toBe(NONE)
    expect(fact('before')!.querySelector('li')).toBeNull()
    expect(links('before')).toEqual(linked)
  })

  it('what is read of the copy while it is open moves nothing: the sentence changes in its room, commits wait behind a button', async () => {
    await draw(gate(yes), { commits: refused('diff.not_arrived') })
    const room = () => fact('commit')!.querySelector('[data-copy]')!.children.length
    const had = room()
    const now = copy([commit(asked), commit(before)])
    await draw(gate(yes), { commits: now })
    expect([sentence(), room()]).toEqual([HEAD, had])
    expect(since()).toBe(NONE)
    await press(host.querySelector('[data-act="redraw"]'))
    expect([...fact('before')!.querySelectorAll('li')].map(l => l.textContent)).toEqual(['bbbbbbbb subject b'])
    // One more in the same comparison waits as well.
    await draw(gate(yes), { commits: copy([commit(asked), commit(sha('d')), commit(before)]) })
    expect(since()).toBe('Since then, 1 commit:')
    expect(fact('before')!.querySelectorAll('li')).toHaveLength(1)
  })

  it('the commits since belong to one comparison: when the copy lists an end no more they go, and leave their room until the list is drawn anew', async () => {
    const rows = () => ['ul:not(.invisible) li', 'ul.invisible li'].map(of => fact('before')!.querySelectorAll(of).length)
    const now = copy([commit(asked), commit(before)])
    await draw(gate(yes), { commits: now })
    expect(rows()).toEqual([1, 0])
    for (const gone of [copy([commit(sha('d'))]), copy([commit(asked), commit(sha('d'))]), refused('diff.not_arrived')]) {
      await draw(gate(yes), { commits: gone })
      expect(since()).toBe(NONE)
      expect(rows()).toEqual([0, 1])
      await draw(gate(yes), { commits: now })
      expect(since()).toBe('Since then, 1 commit:')
      expect(rows()).toEqual([1, 0])
    }
    await draw(gate(yes), { commits: copy([commit(sha('d'))]) })
    await press(host.querySelector('[data-act="redraw"]'))
    expect(rows()).toEqual([0, 0])
  })

  it('another yes before it, given while it is open, is another comparison: its own commits, and none of the old one’s', async () => {
    const commits = copy([commit(asked), commit(sha('d')), commit(before)])
    await draw(gate(yes), { commits })
    expect([...fact('before')!.querySelectorAll('li')].map(l => l.textContent)).toEqual(['dddddddd subject d', 'bbbbbbbb subject b'])
    await again(gate({ before: { gate: ID(3), no: 3, commit: sha('d') } }))
    expect(fact('before')!.textContent).toMatch(/^You said yes to dddddddd in i14#3\./)
    expect(since()).toBe('Since then, 1 commit:')
    expect([...fact('before')!.querySelectorAll('li')].map(l => l.textContent)).toEqual(['bbbbbbbb subject b'])
    await again(gate({ before: { gate: ID(3), no: 3, commit: sha('e') } }))
    expect(since()).toBe(NONE)
    expect(fact('before')!.querySelector('li')).toBeNull()
  })

  it('the reviews and the tests of this commit, apart, and the findings of the whole line', async () => {
    const ran = (n: number, kind: string, subkind?: string) => ({ task: ID(n), no: n, kind, subkind, asked: null, ran_model: null })
    const of = (reviews: object[], findings: object = {}) => gate({ shows: shows({ reviews, findings: { open: 0, accepted: 0, rejected: 0, deferred: 0, unhandled: 0, ...findings } }) })
    await draw(of([ran(2, 'review', 'code-review'), ran(3, 'tests')], { accepted: 3, rejected: 1 }), { commits: copy([commit(asked)]) })
    expect(fact('reviewed')!.textContent).toBe('Code review i14#2 · Tests i14#3 (this commit)')
    expect(fact('findings')!.textContent).toBe('0 open · 3 accepted, all handled · 1 rejected (the whole line)')
    await again(of([ran(3, 'tests')], { open: 1, accepted: 3, unhandled: 3 }))
    expect(fact('reviewed')!.textContent).toBe('no review of this commit · Tests i14#3 (this commit)')
    expect(fact('findings')!.textContent).toBe('1 open · 3 accepted, 2 not handled (the whole line)')
    await again(of([]))
    expect(fact('reviewed')!.textContent).toBe('no review of this commit')
    expect(fact('findings')!.textContent).toBe('no finding')
  })

  it.each<[string, Parameters<typeof draw>[1]]>([
    ['as another names them', { list: [row(1), row(2, { kind: 'review', title: 'i14#9 passed · Findings: none' }), row(4, { kind: 'gate', title: 'all green' })] }],
    ['before the intent’s tasks are read', { unread: true, lines: [] }],
    ['when they could not be read', { failed: { error: new Unreachable('lost'), retry: () => {} } }],
  ])('the record names a task by its kind and number alone, each a way to it: %s', async (_, o) => {
    const reviews = [{ task: ID(2), no: 2, kind: 'review', subkind: 'security-review', asked: null, ran_model: null }]
    await draw(gate({ before: { gate: ID(4), no: 4, commit: before }, shows: shows({ reviews }) }), o)
    expect(fact('reviewed')!.textContent).toBe('Security review i14#2 (this commit)')
    expect(fact('before')!.textContent).toMatch(/^You said yes to cccccccc in i14#4\./)
    const names = [...facts().querySelectorAll('button')].filter(b => b.textContent!.startsWith('i14#'))
    for (const b of names) await press(b)
    expect(got.went).toEqual([ID(4), ID(2)].map(task => ({ kind: 'intent', project: 'p', intent: 'i1', task })))
  })

  it('its two answers, each with what follows from it', async () => {
    await draw(gate(), { commits: copy([commit(asked)]) })
    const options = [...host.querySelectorAll('[data-gate-form] [role=radiogroup] label')].map(l => l.textContent)
    expect(options).toEqual([
      'Yes The team may request the merge of exactly this commit into main, also after a failed try, and of no other.',
      'No The team may not, until you say yes to a new gate. The teamlead gets your note, which is needed.',
    ])
    expect([radio(0), radio(1)].map(r => r.getAttribute('aria-checked'))).toEqual(['false', 'false'])
    expect(output().textContent).not.toMatch(/\b(Done|Problem|OK|Needs changes)\b/)
    await press(radio(1))
    await press(host.querySelector('[data-gate-form] [type=submit]'))
    expect(host.querySelector('[data-gate-form] [role=alert]')!.textContent).toBe('A no needs a note: it goes to the teamlead.')
  })

  it('on a line that was dropped, both answers say that no merge of it can be requested any more', async () => {
    await draw(gate({ dropped: true }), { commits: copy([commit(asked)]) })
    const says = 'The line is dropped: no merge of it can be requested any more.'
    expect([...host.querySelectorAll('[data-gate-form] [role=radiogroup] label')].map(l => l.textContent)).toEqual([`Yes ${says}`, `No ${says}`])
  })

  it('dropped itself, it says nothing of its branch and base: its line may have another since; the commit it was for stays', async () => {
    await draw(gate({}, { state: 'dropped' }), { commits: copy([commit(asked)]) })
    expect(fact('merge')).toBeNull()
    expect(fact('commit')!.textContent).toContain(asked)
  })

  it.each([['done', 'Yes'], ['problem', 'No']] as const)('answered %s, its head, its answer and its output say %s', async (result, word) => {
    const o = version(2, 1, { gate: true, task_no: 6 })
    got.output = { output: o, answer: { result }, text: 'after the release', files: [] }
    await draw(gate({}, { state: 'answered', output: o, answers: [
      { id: 'a0', task: ID(1), result: 'problem', text: 'late', at: '2026-11-20T10:00:00Z', progress: 'not_accepted', reason: 'already_answered', files: [] },
      { id: 'a1', task: ID(1), result, text: 'after the release', at: '2026-11-20T10:00:00Z', progress: 'confirmed', reason: null, files: [] },
    ] }), { commits: copy([commit(asked)]) })
    expect(head().textContent).toBe(`Merge · ${word}`)
    expect(output().querySelector('[data-answer="confirmed"]')!.textContent).toMatch(new RegExp(`^${word} · `))
    await press(output().querySelector('[data-output]')!)
    await settle()
    expect(document.querySelector('[data-output-body]')!.textContent).toBe(`Result${word}Your wordsafter the release`)
    expect(fact('merge')!.textContent, 'what it was about stays').toContain('into main')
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
    await press(button('No longer needed')!)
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
    await press(button('No longer needed')!)
    await write('old')
    got.drop.mockRejectedValue(new Refused(422, { code: 'work.task_over', error: 'task 1 is over' } as never))
    await press(button('Mark no longer needed')!)
    await pass(HOLD_MS + 50)
    expect(foot()!.querySelector('[role="alert"]')).not.toBeNull()
    expect(field().value).toBe('old')
    await press(button('Cancel')!)
    expect(foot()!.querySelector('[role="alert"], input:not([type=file])')).toBeNull()
    expect(button('No longer needed')).toBeDefined()
  }, 15_000)

  it('an answer that was lost is not said to be no record', async () => {
    await draw(whole())
    await press(button('No longer needed')!)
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
      const wanted = open && intent === 'delegated' ? ['Add to what it asks', ...(team === 'working' ? ['No longer needed'] : [])] : null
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
    await press(button('Add to what it asks')!)
    expect(button('Add')).toHaveProperty('disabled', true)
    await write('Keep the old name')
    await press(button('Add')!)
    expect(got.add.mock.calls).toEqual([[ID(1), 'Keep the old name', []]])
    expect(button('Add to what it asks')).toBeDefined()
    await again(whole({ notes: [{ ...note(1, 'Keep the old name', 'user'), id: 'n9' }] }))
    const li = input().querySelector('li')!
    expect(li.textContent).toMatch(/^You added to what it asks · .*Keep the old name/)
    expect([li.hasAttribute('data-held'), host.querySelector('[data-came-place] [data-came]')]).toEqual([false, null])
  })

  it('an addition refused keeps its text, and says so', async () => {
    await draw(whole())
    await press(button('Add to what it asks')!)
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
    await press(button('Add to what it asks')!)
    await attach('shot.png')
    expect(names()).toBe(1)
    await press(button('Add')!)
    expect(got.add.mock.calls.map(c => [c[0], c[1], c[2].map((f: File) => f.name)])).toEqual([[ID(1), '', ['shot.png']]])
  })

  it('on its way, nothing of it changes and it is not sent twice, also by a panel opened again; then it is gone', async () => {
    await draw(whole())
    await press(button('Add to what it asks')!)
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
    expect(button('Add to what it asks')).toBeDefined()
    await reopen()
    expect(foot()!.querySelector('textarea')).toBeNull()
    // Its id reached the panel that was opened on the way: drawn at once when it is read.
    await again(whole({ notes: [{ ...note(1, 'Keep the old name', 'user'), id: 'n9' }] }))
    expect(input().querySelector('li')).not.toBeNull()
  })

  it('refused while its panel was closed, it says so when opened again, with the words and the files', async () => {
    await draw(whole())
    await press(button('Add to what it asks')!)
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
    await press(button('Add to what it asks')!)
    expect([field().value, names(), foot()!.querySelector('[role="alert"]')]).toEqual(['', 0, null])
  })

  // From elsewhere, while the user writes: every way the task takes no more.
  it.each([
    ['delivered', { state: 'delivered' as const }, {}, 'The task is done'],
    ['dropped', { state: 'dropped' as const, dropped: dropped('lead') }, {}, 'The task is no longer needed'],
    ['its intent abandoned', {}, { intent: 'abandoned' as const }, 'The intent has ended'],
  ])('%s: what the user is writing stays, the same field with its focus, says why, and cannot be sent', async (_, task, around, why) => {
    await draw(whole())
    await press(button('Add to what it asks')!)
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
    await press(button('No longer needed')!)
    await write('superseded')
    const mine = field()
    await draw(whole(task, NAMES), around)
    await again(whole(task, NAMES))
    expect(field()).toBe(mine)
    expect([mine.value, mine.readOnly, button('Mark no longer needed'), button('Discard') !== undefined]).toEqual(['superseded', true, undefined, true])
    expect(foot()!.textContent).toMatch(/this cannot be sent|lead-14 marked it no longer needed/)
    act(() => root.render(null))
    await draw(whole())
    await press(button('No longer needed')!)
    await write('superseded')
    await press(button('Mark no longer needed')!)
    await draw(whole(task, NAMES), around)
    await again(whole(task, NAMES))
    await pass(HOLD_MS + 50)
    expect(got.drop).not.toHaveBeenCalled()
    expect([field().value, field().readOnly]).toEqual(['superseded', true])
  }, 15_000)
})

describe('its commits', () => {
  const on = line
  const commit = (hash: string, o: Partial<Commit> = {}): Commit => ({ hash, subject: `subject ${hash}`, author: 'a', date: '', task: 'i14#1', changed: { merge: false, files: 2, add: 1200, del: 3, paths: ['src/a.rs', `src/${hash}.rs`] }, ...o })
  const given = (items: Commit[], more = false): Commits => new Map([['l1', { items, more }]])
  const unread = (code: string, there?: LineCode): Commits => new Map([['l1', { error: new Refused(422, { kind: 'invalid', code, message: code } as never), there }]])
  /** No code of the line has arrived; `link`: where its machine is. */
  const none = (link: MachineLink) => unread('diff.not_arrived', { line: 'l1', copy: { state: 'none' }, machine: { id: 'm', name: 'nas', link } })
  const lines = () => [...output().querySelectorAll('[data-commit]')].map(e => e.textContent)
  /** Where what came waits, while there is some. */
  const redraw = () => host.querySelector('[data-act="redraw"]')
  const byName = (name: string) => [...host.querySelectorAll('button')].find(b => b.textContent === name)
  const done = whole({ state: 'delivered', delivery: 'm5', delivery_note: 'All of it' })
  beforeEach(() => {
    got.read.splice(0)
    got.link.mockReset().mockResolvedValue({ commit: 'c' })
    got.unlink.mockReset().mockResolvedValue({ commit: 'c' })
  })

  it('stand at the head of Output, the oldest first: the subject, the files, the lines, and whether by hand', async () => {
    await draw(done, { on, commits: given([commit('c3', { task: null, changed: { merge: false, files: 1, add: 0, del: 5, paths: [] } }), commit('c2', { task: 'i14#2' }), commit('c1')]), list: [row(1, { linked: ['c3'] }), ...rows.slice(1)] })
    expect(lines()).toEqual(['subject c1 · 2 files +1,200 −3', 'subject c3 · 1 file +0 −5 · linked by hand · Unlink'])
    expect(output().textContent!.indexOf('subject c3')).toBeLessThan(output().textContent!.indexOf('All of it'))
    expect(got.read).toEqual([])
    expect(output().textContent).not.toContain('Older commits are not listed.')
    await draw(done, { on, commits: given([commit('c1')], true) })
    expect(output().textContent).toContain('Older commits are not listed.')
  })

  it('one linked by hand is let go by the user, once; refused, it says why', async () => {
    const list = [row(1, { linked: ['c1'] }), ...rows.slice(1)]
    got.unlink.mockRejectedValueOnce(new Refused(404, { code: 'commit.not_linked', message: 'not linked' } as never))
    await draw(done, { on, commits: given([commit('c1', { task: null })]), list })
    await press(byName('Unlink')!)
    expect(output().querySelector('[role="alert"]')).not.toBeNull()
    await press(byName('Unlink')!)
    expect(got.unlink.mock.calls).toEqual([['c1', ID(1)], ['c1', ID(1)]])
    expect(output().querySelector('[role="alert"]')).toBeNull()
    await draw(done, { on, commits: given([commit('c1', { task: null })]) })
    expect(lines(), 'by the user’s own act it goes at once').toEqual([])
  })

  it('one that comes over what is read waits behind a button; before anything is handed in it is just there', async () => {
    await draw(whole(), { on, commits: given([commit('c1')]) })
    await draw(whole(), { on, commits: given([commit('c2'), commit('c1')]) })
    expect(lines()).toHaveLength(2)
    act(() => root.render(null))
    await draw(done, { on, commits: given([commit('c1')]) })
    await draw(done, { on, commits: given([commit('c2'), commit('c1')]) })
    expect(lines()).toHaveLength(1)
    // A browser leaves the focus on what was pressed: it goes on to the list, or the button would stay.
    act(() => (redraw() as HTMLElement).focus())
    await press(redraw())
    expect(lines()).toHaveLength(2)
    expect(redraw()).toBeNull()
  })

  it('a line that is closed is read by the panel itself, and one that cannot be read says so', async () => {
    got.commits = { commits: [commit('c1')], more_commits: false }
    await draw(done, { on: { ...on, state: 'closed' }, commits: new Map() })
    expect(got.read).toEqual(['l1'])
    expect(lines()).toHaveLength(1)
    act(() => root.render(null))
    await draw(done, { on, commits: unread('diff.unreadable') })
    expect(output().textContent).toContain('The commits could not be read.')
  })

  it('where no code has arrived, a task and a review of it say what the code page says, never that there is none', async () => {
    const said = { connected: 'No code has arrived yet.', removed: 'No code of this line arrived.' }
    const review = whole({ kind: 'review', reviews: ID(2) })
    for (const [state, words] of Object.entries(said)) {
      const commits = none({ state } as MachineLink)
      await draw(done, { on, commits })
      expect(output().textContent).toContain(words)
      act(() => root.render(null))
      await draw(review, { on, commits })
      expect(input().querySelector('[data-changed]')!.textContent).toBe(words)
      act(() => root.render(null))
    }
    // Once it arrives, the commits.
    await draw(whole(), { on, commits: none({ state: 'connected' }) })
    await draw(whole(), { on, commits: given([commit('c1')]) })
    expect(lines()).toHaveLength(1)
    expect(output().textContent).not.toContain(said.connected)
    act(() => root.render(null))
    // Over what is read, its line stays until they are taken, and says nothing.
    for (const [answer, at] of [[done, output], [review, input]] as const) {
      await draw(answer, { on, commits: none({ state: 'connected' }) })
      await draw(answer, { on, commits: given([commit('c1'), commit('c2', { task: 'i14#2' })]) })
      const line = [...at().querySelectorAll('.invisible')]
      expect(line.map(e => e.textContent)).toEqual([said.connected])
      act(() => (redraw() as HTMLElement).focus())
      await press(redraw())
      expect(at().textContent).not.toContain(said.connected)
      expect(at().textContent).toContain(at === output ? 'subject c1' : 'src/c2.rs')
      act(() => root.render(null))
    }
  })

  it('a task that is not to change code never says that none has arrived; commits of it are shown as any', async () => {
    const said = 'No code has arrived yet.'
    for (const kind of ['research', 'design', 'tests', 'review'] as const)
      for (const state of ['todo', 'delivered'] as const) {
        const t = whole({ kind, state, ...(state === 'delivered' && { delivery: 'm5', delivery_note: 'All of it' }) })
        await draw(t, { on, commits: none({ state: 'connected' }) })
        expect(output().textContent, `${kind}, ${state}`).not.toContain(said)
        act(() => root.render(null))
        await draw(t, { on, commits: given([commit('c1')]) })
        expect(lines(), `${kind}, ${state}`).toHaveLength(1)
        act(() => root.render(null))
        await draw(t, { on, commits: unread('diff.unreadable') })
        expect(output().textContent, `${kind}, ${state}`).toContain('The commits could not be read.')
        act(() => root.render(null))
      }
  })

  it('the first code that has none of the reviewed task’s says so, in the place of what was said before', async () => {
    const review = whole({ kind: 'review', reviews: ID(2) })
    await draw(review, { on, commits: none({ state: 'connected' }) })
    await draw(review, { on, commits: given([commit('c1', { task: 'i14#3' })]) })
    const said = input().querySelector('[data-changed]')!
    const unseen = [...said.querySelectorAll('.invisible')].map(e => e.textContent)
    expect([said.textContent!.replace(unseen.join(''), ''), unseen]).toEqual(['No changes yet', ['No code has arrived yet.']])
    expect(redraw()).toBeNull()
  })

  it('until they are read nothing is drawn that they would move, for no longer than a moment', async () => {
    await draw(done, { on, commits: new Map() })
    expect(host.querySelector('[data-placeholder]')).not.toBeNull()
    await act(() => new Promise(r => setTimeout(r, 2050)))
    expect(output().textContent).toContain('All of it')
    await draw(done, { on, commits: given([commit('c1')]) })
    expect(lines()).toEqual([])
    expect(redraw()).not.toBeNull()
  })

  it('a review read before the intent’s tasks waits for them: what its task changed is there at once, not behind a button', async () => {
    const review = whole({ kind: 'review', reviews: ID(2) })
    await draw(review, { on, unread: true })
    expect(host.querySelector('[data-placeholder]')).not.toBeNull()
    await draw(review, { on, commits: given([commit('c1', { task: 'i14#2' })]) })
    expect(input().querySelector('[data-changed]')!.textContent).toBe('src/a.rs, src/c1.rs')
    expect(redraw()).toBeNull()
  })

  it('a review’s Input names the files its task’s commits changed, a merge’s aside, each once; none yet says so', async () => {
    const of = { on, commits: given([commit('m1', { task: 'i14#2', changed: { merge: true, files: 9, add: 0, del: 0, paths: [] } }), commit('c2', { task: 'i14#2' }), commit('c1', { task: 'i14#2' })]) }
    const review = (o = {}) => whole({ kind: 'review', reviews: ID(2), ...o })
    await draw(review(), of)
    expect(input().querySelector('[data-changed]')!.textContent).toBe('src/a.rs, src/c1.rs, src/c2.rs')
    expect(output().querySelector('[data-commit]')).toBeNull()
    act(() => root.render(null))
    await draw(review(), { on, commits: given([]) })
    expect(input().textContent).toContain('No changes yet')
    // One that comes waits, and what was said is not true any more; its line stays, so nothing moves.
    await draw(review(), of)
    expect(redraw()).not.toBeNull()
    expect(input().querySelector('[data-changed]')!.textContent).toBe('')
    act(() => root.render(null))
    // The answer had no room for its paths.
    await draw(review(), { on, commits: given([commit('c1', { task: 'i14#2', changed: { merge: false, files: 1, add: 1, del: 0, paths: [] } })]) })
    expect(input().querySelector('[data-changed]')!.textContent).toBe(' …')
    act(() => root.render(null))
    // Over, it waits for none.
    await draw(review({ state: 'delivered' }), { on, commits: given([]) })
    expect(input().textContent).not.toContain('No changes yet')
  })

  it('a review’s own, linked to it by hand, stand in its Output', async () => {
    await draw(whole({ kind: 'review', reviews: ID(2) }), { on, commits: given([commit('c1', { task: null })]), list: [row(1, { kind: 'review', linked: ['c1'] }), ...rows.slice(1)] })
    expect(lines()).toEqual(['subject c1 · 2 files +1,200 −3 · linked by hand · Unlink'])
  })

  describe('of no task', () => {
    const loose = (o: { commits?: Commits; list?: TaskRow[]; hash?: string; failed?: { error: unknown; retry: () => void } } = {}) =>
      <LoosePanel address={{ kind: 'intent', project: 'p', intent: 'i1', commit: 'c9' }} hash={o.hash ?? 'c9'} intentNo={14} lines={[on]} rows={'list' in o ? o.list : [row(1, { state: 'delivered' }), row(2, { kind: 'gate' }), row(3, { line: 'l2' }), row(4, { state: 'todo' })]} commits={'commits' in o ? o.commits : given([commit('c9', { task: null })])} failed={o.failed} narrow={false} />

    it('says what it is, that no task is named, and takes the task it belongs to', async () => {
      await draw(done, { node: loose() })
      expect(host.textContent).toContain('Unregistered')
      expect(host.textContent).toContain('subject c9 · 2 files +1,200 −3')
      expect(host.textContent).toContain('The commit names no task, so its input is unknown.')
      const pick = host.querySelector('[role="combobox"]')!
      expect(pick.getAttribute('aria-label')).toBe('It belongs to task')
      act(() => void pick.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true })))
      const options = [...document.querySelectorAll('[role="option"]')]
      expect(options.map(o => o.textContent), 'the tasks of its line, no gate').toEqual(['i14#1 task 1', 'i14#4 task 4'])
      await act(async () => void options[1]!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })))
      expect(got.link.mock.calls).toEqual([[ID(4), 'c9']])
      await draw(done, { node: loose({ list: [row(1, { linked: ['c9'] })] }) })
      expect(host.querySelector('[role="combobox"]')).toBeNull()
      await press(host.querySelector('[data-owner]'))
      expect(got.went.pop()).toEqual({ kind: 'intent', project: 'p', intent: 'i1', task: ID(1) })
    })

    it('its head says what its node says, by the tasks of its own line, and no word before they are read', async () => {
      const commits: Commits = new Map([['l1', { items: [commit('c8', { task: null })], more: false }], ['l2', { items: [commit('c9', { task: null })], more: false }]])
      const list = [row(1, { state: 'delivered' }), row(2, { line: 'l2', state: 'delivered' }), row(3, { line: 'l2' })]
      const head = () => host.querySelector('[data-panel-head]')!
      const nodes = looseNodes(looseOf(commits, () => null, list), new Map([[ID(1), { x: 0, y: 0 }]]), { intentNo: 14, branchOf: () => null, agents: new Map(), picked: null, pickedLine: null, nodeRole: 'task' }, new Map())
      expect(nodes.map(n => [n.id, n.data.look])).toEqual([['c8', 'loose'], ['c9', 'quiet']])
      for (const [hash, word] of [['c8', 'Unregistered'], ['c9', 'Commit']] as const) {
        act(() => root.render(null))
        await draw(done, { node: loose({ commits, hash, list: undefined }) })
        expect(head().textContent).toBe(` · ${hash}`)
        expect(head().querySelector('[data-placeholder]')).not.toBeNull()
        await draw(done, { node: loose({ commits, hash, list }) })
        expect(head().textContent).toBe(`${word} · ${hash}`)
      }
    })

    it('once it is a task’s it is a commit, no gap, whether that is said or taken back while it is open', async () => {
      const handed = (linked: string[]) => loose({ list: [row(1, { state: 'delivered', linked })] })
      const said = () => [host.querySelector('[data-panel-head]')!.textContent, host.textContent!.includes('The commit names no task'), host.querySelector('[data-owner]')?.textContent]
      await draw(done, { node: handed([]) })
      expect(said()).toEqual(['Unregistered · c9', true, undefined])
      await draw(done, { node: handed(['c9']) })
      expect(said()).toEqual(['Commit · c9', false, 'i14#1 task 1'])
      await draw(done, { node: handed([]) })
      expect(said()).toEqual(['Unregistered · c9', true, undefined])
    })

    it('the tasks could not be read: says so, and reads them again', async () => {
      const retry = vi.fn()
      await draw(done, { node: loose({ commits: undefined, list: undefined, failed: { error: new Error('no'), retry } }) })
      expect(host.querySelector('[data-placeholder]')).toBeNull()
      expect(host.querySelector('[data-panel-head]')!.textContent).toBe('Commit · c9')
      await press(host.querySelector('[data-failed] button'))
      expect(retry).toHaveBeenCalledOnce()
    })

    it('one the lines do not have is not here; it closes to the flow', async () => {
      await draw(done, { node: loose({ commits: undefined }) })
      expect(host.querySelector('[data-placeholder]')).not.toBeNull()
      await draw(done, { node: loose({ commits: given([]) }) })
      expect(host.querySelector('[data-not-here]')).not.toBeNull()
      for (const [commits, words] of [[unread('diff.unreadable'), 'The commits could not be read.'], [none({ state: 'connected' }), 'No code has arrived yet.']] as const) {
        await draw(done, { node: loose({ commits }) })
        expect(host.querySelector('[data-not-here]')).toBeNull()
        expect(host.textContent).toContain(words)
      }
      await press(host.querySelector('[data-close]'))
      expect(got.went.pop()).toEqual({ kind: 'intent', project: 'p', intent: 'i1', view: 'flow' })
    })

    it('whose it is is worked out once, not for each task', async () => {
      let read = 0
      const list = Array.from({ length: 50 }, (_, i) => Object.defineProperty(row(i + 1), 'linked', { get: () => void read++ }))
      await draw(done, { node: loose({ list }) })
      expect(read / list.length).toBeLessThan(5)
    })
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
