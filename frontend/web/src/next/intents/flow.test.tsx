// The flow's layout and its nodes (page.md 5.1, 21.7's P3): the layout runs in the worker only
// when the graph's shape changes; a task's change makes its node's object again and no other,
// so React Flow draws that node again and nothing else; a picked line marks its nodes and dims
// the rest, and nothing moves. The worker is replaced by a fake layouter that counts its calls.
import { act, useMemo, useRef } from 'react'
import i18n from 'i18next'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Edge } from '@xyflow/react'
import '@/i18n'
import '@/i18n/next'
import type { Agent, IntentOne, Line, MergeRequest, TaskRow } from '../api/wire'
import { look, shapeKey, shapeOf, taskName, type Shape } from './graph'
import { lay, type Placed } from './layout'
import { Refused } from '../api/client'
import { Live } from '../api/live'
import { LiveContext } from '../api/useLive'
import { LAYOUT_BOUND_MS, LayoutTimedOut, LayouterContext, useLaidOut, WorkerLayouter, type Layouter, type LayoutState } from './laid'
import { Flow, flowAria, LayoutLine } from './Flow'
import { useIntentText } from './text'
import { LineKey } from './LineKey'
import { drawingOf, type EdgeCache, type FlowNode, type NodeCache } from './nodes'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

// The key's reads: the project's repositories (one, `r1`), and no message.
const read = vi.hoisted(() => ({ beginnings: [] as string[][], messages: [] as string[], dropped: [] as string[][], refusal: null as Error | null }))
vi.mock('../api/calls', () => ({
  tasks: () => new Promise(() => {}), liveAgents: async () => [],
  project: async () => ({ project: { id: 'p' }, repositories: [{ id: 'r1', project: 'p', name: 'app', source: { kind: 'remote', url: 'x' }, state: 'active' }] }),
  beginnings: async (ids: string[]) => {
    read.beginnings.push(ids)
    return ids.map(id => ({ id, text: `what ${id} taught\nmore` }))
  },
  message: async (id: string) => {
    read.messages.push(id)
    return { message: { id, text: `handed over in ${id}` } }
  },
  dropLine: async (id: string, why: string) => {
    if (read.refusal) throw read.refusal
    read.dropped.push([id, why])
  },
}))
const live = new Live({ hidden: () => false }, () => 0)
const withLive = (n: React.ReactNode) => <LiveContext.Provider value={live}>{n}</LiveContext.Provider>

let root: Root, host: HTMLDivElement
beforeEach(() => {
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

const task = (no: number, o: Partial<TaskRow> = {}): TaskRow => ({ id: `t${no}`, intent: 'i', no, line: 'l1', kind: 'implement', title: `task ${no}`, state: 'todo', agent: null, blind: false, after: [], ...o })

/** A layouter whose answers the test lets go (or fails), one by one; it counts what it was asked. */
class Fake implements Layouter {
  asked: Shape[] = []
  private open: { ok: () => void; fail: () => void }[] = []
  lay(shape: Shape, signal: AbortSignal): Promise<Placed> {
    this.asked.push(shape)
    return new Promise((ok, fail) => {
      const entry = { ok: () => ok(lay(shape)), fail: () => fail(new Error('the worker failed')) }
      this.open.push(entry)
      signal.addEventListener('abort', () => {
        this.open = this.open.filter(e => e !== entry)
        fail(signal.reason)
      })
    })
  }
  async answer() {
    await act(async () => {
      for (const f of this.open.splice(0)) f.ok()
    })
  }
  async fail() {
    await act(async () => {
      for (const f of this.open.splice(0)) f.fail()
    })
  }
}

/** What a draw of the flow gave: its nodes and edges (the objects React Flow is handed), and the layout's state. */
let drawn: FlowNode[] = []
let lines: Edge[] = []
let layout: LayoutState = { kind: 'waiting' }

const edgeWords = { role: 'dependency', label: (a: TaskRow, b: TaskRow, main: boolean) => `${taskName(14, b)} after ${taskName(14, a)}${main ? ' (main)' : ''}` }

/** The flow's graph as Graph draws it, without React Flow: the picture's nodes and edges, the layout's line beside. */
function Probe({ tasks, pickedLine = null, agents = [] }: { tasks: TaskRow[]; pickedLine?: string | null; agents?: Agent[] }) {
  const shape = useMemo(() => shapeOf(tasks), [tasks])
  const { picture, state, retry } = useLaidOut(shape)
  const caches = useRef({ nodes: new Map() as NodeCache, edges: new Map() as EdgeCache })
  ;({ nodes: drawn, edges: lines } = drawingOf(picture, tasks, { intentNo: 14, branchOf: l => `feat/${l}`, agents: new Map(agents.map(a => [a.id, a])), picked: null, pickedLine, nodeRole: 'task' }, edgeWords, caches.current))
  layout = state
  return <LayoutLine state={state} retry={retry} />
}

function draw(fake: Layouter, tasks: TaskRow[], pickedLine: string | null = null, agents: Agent[] = []) {
  act(() =>
    root.render(
      <LayouterContext.Provider value={() => fake}>
        <Probe tasks={tasks} pickedLine={pickedLine} agents={agents} />
      </LayouterContext.Provider>,
    ),
  )
}

const three = () => [task(1), task(2, { after: ['t1'] }), task(3, { after: ['t1'], line: 'l2' })]

it('draws the review subject once without making it a prerequisite', async () => {
  const fake = new Fake()
  const review = task(2, { kind: 'review', state: 'doing', review_of: 't1' })
  const subject = task(1, { kind: 'gate', state: 'waiting' })
  draw(fake, [subject, review])
  await fake.answer()
  expect(lines.map(e => [e.source, e.target])).toEqual([['t1', 't2']])
  expect(drawn.find(n => n.id === 't2')!.data.waits).toBe(false)
  expect(lines[0]!.className).not.toContain('waits')
  expect(shapeOf([subject, { ...review, after: ['t1'] }]).edges).toEqual([['t1', 't2']])
  expect(shapeOf([review]).edges).toEqual([])
})

it('draws each visible finding source once, including shared review and prerequisite edges', () => {
  const fix = task(4, { after: ['t1'], review_of: 't2', finding_sources: ['t3', 't1', 't3', 't2', 'hidden', 't4'] })
  expect(shapeOf([task(1), task(2), task(3), fix]).edges).toEqual([['t1', 't4'], ['t2', 't4'], ['t3', 't4']])
  expect(shapeOf([fix]).edges).toEqual([])
})

it('lays out a fix below its finding source while only a prerequisite can make it wait', async () => {
  const fake = new Fake()
  const gate = task(1, { kind: 'gate', state: 'waiting' })
  const fix = task(2, { state: 'doing', finding_sources: ['t1'] })
  draw(fake, [gate, fix])
  await fake.answer()
  expect(lines.map(e => [e.id, e.className])).toEqual([['t1>t2', 'flow-edge flowing also']])
  expect(drawn[1]!.position.y).toBeGreaterThan(drawn[0]!.position.y)
  expect(drawn[1]!.data.waits).toBe(false)
  draw(fake, [gate, { ...fix, state: 'dropped' }])
  expect(lines.map(e => e.className)).toEqual(['flow-edge none also'])
  draw(fake, [gate, { ...fix, after: ['t1'] }])
  expect(lines.map(e => e.className)).toEqual(['flow-edge waits'])
  expect(drawn[1]!.data.waits).toBe(true)
  expect(fake.asked).toHaveLength(1)
})

describe('lines from given outputs', () => {
  it('keeps a way out of a cycle and preserves a stronger edge even with an alternate path', async () => {
    const fake = new Fake()
    const rows = [task(1, { review_of: 't2' }), task(2, { after: ['t1'] }), task(3, { given_sources: ['t2', 't1', 't2', 'hidden', 't3'] })]
    draw(fake, rows)
    await fake.answer()
    expect(lines.map(e => e.id).sort()).toEqual(['t1>t2', 't2>t1', 't2>t3'])
    draw(fake, [task(1, { ...rows[0], blocks: 't3' }), rows[1]!, rows[2]!])
    await fake.answer()
    expect(lines.map(e => e.id).sort()).toEqual(['t1>t2', 't1>t3', 't2>t1'])
  })

  const trials = [
    { after: [[1, 2], [5, 6]], cause: [], given: [[3, 5], [4, 5]], keep: [[3, 5], [4, 5]] },
    { after: [[2, 4], [5, 6]], cause: [[4, 5]], given: [[2, 5]], keep: [] },
    { after: [[1, 2], [3, 4], [5, 6], [7, 8], [9, 10], [11, 12]], cause: [[2, 3], [2, 5], [6, 7], [10, 11]], given: [[1, 3], [3, 5], [3, 9], [8, 9], [9, 11]], keep: [[3, 5], [8, 9]] },
  ]
  it.each(trials)('draws just the necessary given edges ($given)', async ({ after, cause, given, keep }) => {
    const fake = new Fake()
    const sources = (edges: number[][], no: number) => edges.filter(([, target]) => target === no).map(([source]) => `t${source}`)
    const rows = Array.from({ length: 12 }, (_, i) => task(i + 1, {
      after: sources(after, i + 1), finding_sources: sources(cause, i + 1), given_sources: sources(given, i + 1),
    }))
    draw(fake, rows)
    await fake.answer()
    const edges = [...after, ...cause, ...keep].map(([a, b]) => `t${a}>t${b}`).sort()
    expect(lines.map(e => e.id).sort()).toEqual(edges)
    for (const [a, b] of keep) expect(lines.find(e => e.id === `t${a}>t${b}`)!.className).toContain('also')
    draw(fake, [...rows].reverse())
    expect(fake.asked).toHaveLength(1)
  })
})

describe('a node says its kind (page.md 5.1)', () => {
  it('by the word of its own kind, and whether finished work has no check', async () => {
    const fake = new Fake()
    draw(fake, [task(1, { kind: 'review', subkind: 'security-review' }), task(2, { kind: 'design' }), task(3, { state: 'delivered', untested: true })])
    await fake.answer()
    expect(drawn.map(n => [n.data.kind, n.data.subkind, n.data.untested])).toEqual([['review', 'security-review', false], ['design', undefined, false], ['implement', undefined, true]])
    const before = drawn
    // A check run since: that node alone is drawn again.
    draw(fake, [task(1, { kind: 'review', subkind: 'security-review' }), task(2, { kind: 'design' }), task(3, { state: 'delivered' })])
    expect([drawn[1] === before[1], drawn[2] === before[2], drawn[2]!.data.untested]).toEqual([true, false, false])
  })
})

describe("the agent's mark on a node (page.md 5.1)", () => {
  const agent = (state: Agent['state']) => ({ id: 'w', name: 'worker-1', state }) as Agent
  const of = (...states: TaskRow['state'][]) => states.map((state, k) => task(k + 1, { state, agent: 'w' }))
  const marks = async (tasks: TaskRow[], live: Agent[]) => {
    const fake = new Fake()
    draw(fake, tasks, null, live)
    await fake.answer()
    return drawn.map(n => n.data.agent)
  }
  const still = { name: 'worker-1', working: false }

  it('of one agent at work, only the task under way flashes; one not started has its mark, a done one none', async () => {
    expect(await marks(of('delivered', 'doing', 'todo'), [agent('working')])).toEqual([null, { name: 'worker-1', working: true }, still])
  })

  it('an agent that is not at work flashes nowhere', async () => {
    expect(await marks(of('delivered', 'doing', 'todo'), [agent('idle')])).toEqual([null, still, still])
  })

  it('a task that ended has none, its agent open or closed', async () => {
    for (const live of [[agent('working')], [agent('idle')], []]) expect(await marks(of('delivered', 'answered', 'dropped'), live)).toEqual([null, null, null])
  })
})

describe('work that waits for the user (page.md 5.1)', () => {
  it.each([
    ['doing', 'gate', 'waiting', true], ['todo', 'gate', 'waiting', false], ['delivered', 'gate', 'waiting', false], ['dropped', 'gate', 'waiting', false],
    ['doing', 'gate', 'todo', false], ['doing', 'gate', 'answered', false], ['doing', 'gate', 'dropped', false], ['doing', 'implement', 'doing', false],
  ] as const)('a %s task after a %s that is %s says so: %s', async (state, kind, before, waits) => {
    const fake = new Fake()
    draw(fake, [task(1, { state: 'delivered' }), task(2, { kind, state: before }), task(3, { state, after: ['t1', 't2'] })])
    await fake.answer()
    expect(drawn.map(n => n.data.waits)).toEqual([false, false, waits])
    // Its own colour stays its state's; the line from the gate alone is another, and as dashed as ever.
    expect(drawn[2]!.data.look).toBe(look(state))
    const own = state === 'doing' ? 'flowing' : state === 'delivered' ? 'flowed' : 'none'
    expect(lines.map(e => e.className)).toEqual([`flow-edge ${own}`, `flow-edge ${waits ? 'waits' : own} also`])
  })

  it('a gate put before a task is never its main prerequisite, not even its only one', async () => {
    const fake = new Fake()
    draw(fake, [task(1, { kind: 'gate', state: 'waiting', blocks: 't2' }), task(2, { state: 'doing', after: ['t1'] }), task(3, { state: 'doing', after: ['t1'] })])
    await fake.answer()
    expect(lines.map(e => [e.id, e.className, e.ariaLabel])).toEqual([['t1>t2', 'flow-edge waits also', 'i14#2 after i14#1'], ['t1>t3', 'flow-edge waits', 'i14#3 after i14#1 (main)']])
  })

  it('until the last of its gates is over, and only its node is drawn again', async () => {
    const fake = new Fake()
    const at = (a: TaskRow['state'], b: TaskRow['state']) => [task(1, { kind: 'gate', state: a }), task(2, { kind: 'gate', state: b }), task(3, { state: 'doing', after: ['t1', 't2'] }), task(4)]
    draw(fake, at('waiting', 'waiting'))
    await fake.answer()
    const other = drawn[3]
    draw(fake, at('answered', 'waiting'))
    expect(drawn[2]!.data.waits).toBe(true)
    draw(fake, at('answered', 'dropped'))
    expect(drawn[2]!.data.waits).toBe(false)
    expect(drawn[3]).toBe(other)
  })
})

describe("the flow's layout (page.md 5.1)", () => {
  it('a_state_change_lays_nothing_out_again', async () => {
    const fake = new Fake()
    draw(fake, three())
    expect(drawn).toEqual([]) // the placeholder, until the worker answers
    await fake.answer()
    expect(fake.asked).toHaveLength(1)
    const before = drawn
    expect(before.map(n => n.data.name)).toEqual(['i14#1', 'i14#2', 'i14#3'])
    // A new read: new objects, the same shape; task 2 is under way now.
    const changed = three()
    changed[1] = { ...changed[1]!, state: 'doing', title: 'task 2, started' }
    draw(fake, changed)
    expect(fake.asked, 'nothing laid out again').toHaveLength(1)
    expect(drawn[1]!.data.look).toBe('doing')
    expect(drawn[1], 'its node is made again').not.toBe(before[1])
    expect(drawn[1]!.position).toEqual(before[1]!.position)
    expect(drawn[0], 'the others are the same objects: not drawn again').toBe(before[0])
    expect(drawn[2]).toBe(before[2])
  })

  it('a_new_task_lays_out_in_the_worker_while_the_old_picture_stays', async () => {
    const fake = new Fake()
    draw(fake, three())
    await fake.answer()
    const before = drawn
    draw(fake, [...three(), task(4, { after: ['t2', 't3'] })])
    expect(fake.asked).toHaveLength(2)
    expect(drawn.map(n => n.id), 'the old picture, until the new one comes').toEqual(['t1', 't2', 't3'])
    expect(drawn[0]).toBe(before[0])
    await fake.answer()
    expect(drawn.map(n => n.id)).toEqual(['t1', 't2', 't3', 't4'])
    // Below everything it comes after.
    expect(drawn[3]!.position.y).toBeGreaterThan(Math.max(drawn[1]!.position.y, drawn[2]!.position.y))
    // A new dependency between tasks that were there is a new shape too.
    draw(fake, [...three().map(t => (t.id === 't3' ? { ...t, after: ['t1', 't2'] } : t)), task(4, { after: ['t2', 't3'] })])
    expect(fake.asked).toHaveLength(3)
  })

  it('a_picked_line_dims_the_rest_and_keeps_the_layout', async () => {
    const fake = new Fake()
    draw(fake, three())
    await fake.answer()
    const before = drawn
    draw(fake, three(), 'l2')
    expect(fake.asked, 'nothing laid out again').toHaveLength(1)
    expect(drawn.map(n => [n.id, n.data.mark])).toEqual([
      ['t1', 'dim'],
      ['t2', 'dim'],
      ['t3', 'line'],
    ])
    expect(drawn.map(n => n.position)).toEqual(before.map(n => n.position))
    // Shown all again: no mark, the same places.
    draw(fake, three(), null)
    expect(drawn.map(n => n.data.mark)).toEqual([null, null, null])
    expect(drawn.map(n => n.position)).toEqual(before.map(n => n.position))
  })

  it('the roots are on the first rank and a task is below everything it comes after', () => {
    const placed = new Map(lay(shapeOf([task(1), task(2), task(3, { after: ['t1'] }), task(4, { after: ['t3', 't2'] })])).positions.map(([id, x, y]) => [id, { x, y }]))
    expect(placed.get('t1')!.y).toBe(placed.get('t2')!.y)
    expect(placed.get('t3')!.y).toBeGreaterThan(placed.get('t1')!.y)
    expect(placed.get('t4')!.y).toBeGreaterThan(placed.get('t3')!.y)
  })
})

describe('the picture and the layout beside it (page.md 5.1)', () => {
  it('a_new_dependency_keeps_the_old_edges_until_its_layout_comes', async () => {
    const fake = new Fake()
    draw(fake, [task(1), task(2, { after: ['t1'] })])
    await fake.answer()
    expect(lines.map(e => e.id)).toEqual(['t1>t2'])
    const before = drawn.map(n => n.position)
    // The dependency turned round: t1 now comes after t2. Laid out with the old places, its edge
    // would point up; the old picture is drawn whole until the new one comes.
    draw(fake, [task(1, { after: ['t2'] }), task(2)])
    expect(layout.kind).toBe('waiting')
    expect(lines.map(e => e.id), 'the old edges, with the old places').toEqual(['t1>t2'])
    expect(drawn.map(n => n.position)).toEqual(before)
    await fake.answer()
    expect(lines.map(e => e.id)).toEqual(['t2>t1'])
    expect(drawn[0]!.position.y, 't1 is below t2 now').toBeGreaterThan(drawn[1]!.position.y)
  })

  it.each([
    ['delivered', 'todo', 'none'], ['delivered', 'doing', 'flowing'], ['delivered', 'delivered', 'flowed'], ['delivered', 'dropped', 'none'],
    ['todo', 'delivered', 'flowed'], ['doing', 'todo', 'none'], ['doing', 'delivered', 'flowed'], ['dropped', 'doing', 'flowing'],
  ] as const)('a line from a %s task into a %s one takes the state of the one it leads into; the first it comes after is its main one, in look and in words', async (from, state, look) => {
    const fake = new Fake()
    draw(fake, [task(1, { state: from }), task(2, { state: from }), task(3, { state, after: ['t2', 't1'] }), task(4, { state, after: ['t1'] })])
    await fake.answer()
    expect(Object.fromEntries(lines.map(e => [e.id, [e.className, e.ariaLabel]]))).toEqual({
      't1>t3': [`flow-edge ${look} also`, 'i14#3 after i14#1'],
      't2>t3': [`flow-edge ${look}`, 'i14#3 after i14#2 (main)'],
      't1>t4': [`flow-edge ${look}`, 'i14#4 after i14#1 (main)'],
    })
  })

  it('a_failed_layout_after_a_picture_shows_beside_it_and_the_retry_recovers', async () => {
    const fake = new Fake()
    draw(fake, three())
    await fake.answer()
    draw(fake, [...three(), task(4, { after: ['t3'] })])
    await fake.fail()
    expect(layout.kind).toBe('failed')
    expect(drawn.map(n => n.id), 'the old picture stays').toEqual(['t1', 't2', 't3'])
    const alert = host.querySelector('[data-layout="failed"]')
    expect(alert, 'the failure is shown beside the picture').not.toBeNull()
    act(() => alert!.querySelector('button')!.click())
    expect(fake.asked, 'the retry asks again').toHaveLength(3)
    expect(layout.kind).toBe('waiting')
    await fake.answer()
    expect(layout.kind).toBe('done')
    expect(drawn.map(n => n.id)).toEqual(['t1', 't2', 't3', 't4'])
    expect(host.querySelector('[data-layout]')).toBeNull()
  })

  it('the_picture_decides_what_is_drawn_and_a_task_the_read_lost_keeps_what_it_showed', async () => {
    const fake = new Fake()
    const shown = three()
    shown[1] = { ...shown[1]!, state: 'doing' }
    draw(fake, shown)
    await fake.answer()
    const before = drawn
    // The latest read holds only t1, started now; its layout is not back yet.
    draw(fake, [task(1, { state: 'doing' })])
    expect(layout.kind).toBe('waiting')
    expect(drawn.map(n => n.id), "the picture's nodes, all of them").toEqual(['t1', 't2', 't3'])
    expect(lines.map(e => e.id), "and the picture's edges").toEqual(['t1>t2', 't1>t3'])
    expect(drawn[0]!.data.look, "a task the read has: its state from the read").toBe('doing')
    expect(drawn[1], 'a task the read lost: what it last showed').toBe(before[1])
    expect(drawn[2]).toBe(before[2])
    await fake.answer()
    expect(drawn.map(n => n.id)).toEqual(['t1'])
    expect(lines).toEqual([])
  })

  it('a_new_request_for_a_shape_that_failed_before_is_waiting_not_failed', async () => {
    const fake = new Fake()
    const a = three()
    const b = [...three(), task(4, { after: ['t3'] })]
    draw(fake, a)
    await fake.fail()
    expect(layout.kind).toBe('failed')
    draw(fake, b)
    await fake.answer()
    expect(layout.kind).toBe('done')
    // Back to A, no retry: a new request, asked and not answered yet.
    draw(fake, a)
    expect(fake.asked).toHaveLength(3)
    expect(layout.kind, 'its own state, not the earlier request\'s failure').toBe('waiting')
    expect(host.querySelector('[data-layout="failed"]')).toBeNull()
    await fake.answer()
    expect(layout.kind).toBe('done')
    expect(drawn.map(n => n.id)).toEqual(['t1', 't2', 't3'])
  })

  it('the_same_dag_read_in_another_order_is_one_layout', async () => {
    const fake = new Fake()
    const tasks = [task(1), task(2), task(3, { after: ['t1', 't2'] })]
    draw(fake, tasks)
    await fake.answer()
    const reread = [task(3, { after: ['t2', 't1'] }), task(2), task(1)]
    expect(shapeKey(shapeOf(reread))).toBe(shapeKey(shapeOf(tasks)))
    draw(fake, reread)
    expect(fake.asked, 'nothing laid out again').toHaveLength(1)
    expect(layout.kind).toBe('done')
  })
})

/** A worker that answers when the test lets it (`answering`), and says whether it was ended. */
class FakeWorker {
  static made: FakeWorker[] = []
  static answering = false
  onmessage: ((e: MessageEvent) => void) | null = null
  onerror: ((e: unknown) => void) | null = null
  ended = false
  given: number[] = []
  constructor() {
    FakeWorker.made.push(this)
  }
  postMessage(m: { n: number; shape: Shape }) {
    this.given.push(m.n)
    if (FakeWorker.answering) queueMicrotask(() => !this.ended && this.onmessage?.({ data: { n: m.n, placed: lay(m.shape) } } as MessageEvent))
  }
  terminate() {
    this.ended = true
  }
}
const alive = () => FakeWorker.made.filter(w => !w.ended).length

describe("a layout request belongs to the view that asked (page.md 5.1)", () => {
  beforeEach(() => {
    FakeWorker.made = []
    FakeWorker.answering = false
  })
  afterEach(() => vi.useRealTimers())

  it('a_worker_that_never_answers_is_ended_when_its_view_leaves_and_nothing_accumulates', async () => {
    const layouter = new WorkerLayouter(() => new FakeWorker() as unknown as Worker)
    // The view opened and left five times while the worker said nothing.
    for (let k = 0; k < 5; k++) {
      draw(layouter, three())
      expect(layouter.waiting).toBe(1)
      act(() => root.render(null))
      expect(layouter.waiting, 'its request taken back').toBe(0)
      expect(alive(), 'the worker that ran it ended').toBe(0)
    }
    expect(FakeWorker.made).toHaveLength(5)
    // Opened again with a worker that answers: a picture.
    FakeWorker.answering = true
    draw(layouter, three())
    await act(async () => {})
    expect(drawn.map(n => n.id)).toEqual(['t1', 't2', 't3'])
    expect(layouter.waiting).toBe(0)
    expect(alive(), 'the one that answered stays for the next layout').toBe(1)
  })

  it('a_request_asked_again_leaves_the_queue_and_what_still_waits_goes_to_a_new_worker', async () => {
    const layouter = new WorkerLayouter(() => new FakeWorker() as unknown as Worker)
    const first = new AbortController(), second = new AbortController()
    const a = layouter.lay(shapeOf(three()), first.signal)
    const b = layouter.lay(shapeOf([task(9)]), second.signal)
    expect(FakeWorker.made[0]!.given).toEqual([1, 2])
    first.abort(new Error('asked again'))
    await expect(a).rejects.toThrow('asked again')
    expect(FakeWorker.made[0]!.ended, 'its running layout had no asker').toBe(true)
    expect(FakeWorker.made[1]!.given, 'the one still waiting, given to a new worker').toEqual([2])
    FakeWorker.answering = true
    FakeWorker.made[1]!.postMessage({ n: 2, shape: shapeOf([task(9)]) })
    expect((await b).positions).toHaveLength(1)
    expect(layouter.waiting).toBe(0)
  })

  it('a_layout_not_answered_within_the_bound_is_the_failed_state_and_its_retry_starts_a_new_worker', async () => {
    vi.useFakeTimers()
    const layouter = new WorkerLayouter(() => new FakeWorker() as unknown as Worker)
    draw(layouter, three())
    await act(async () => {
      vi.advanceTimersByTime(LAYOUT_BOUND_MS - 1)
    })
    expect(layout.kind).toBe('waiting')
    await act(async () => {
      vi.advanceTimersByTime(1)
    })
    expect(layout).toEqual({ kind: 'failed', error: expect.any(LayoutTimedOut) })
    expect(host.querySelector('[data-layout="failed"]')!.textContent).toContain(`${LAYOUT_BOUND_MS / 1000} s`)
    expect(layouter.waiting, 'its request taken back').toBe(0)
    expect(alive(), 'the silent worker ended').toBe(0)
    FakeWorker.answering = true
    act(() => host.querySelector<HTMLButtonElement>('[data-layout="failed"] button')!.click())
    await act(async () => {})
    expect(FakeWorker.made, 'the retry started a new worker').toHaveLength(2)
    expect(layout.kind).toBe('done')
    expect(drawn.map(n => n.id)).toEqual(['t1', 't2', 't3'])
  })
})

describe("the graph's words to a screen reader (page.md 5.1)", () => {
  afterEach(() => act(() => void i18n.changeLanguage('en')))

  let said: ReturnType<typeof flowAria> = {}
  function Words() {
    const { t } = useIntentText()
    said = flowAria(t)
    return null
  }

  it.each(['ja', 'zh-CN'])('the_graphs_labels_are_in_%s', async lng => {
    const english: string[] = []
    act(() => root.render(<Words />))
    for (const v of Object.values(said)) english.push(typeof v === 'function' ? v({ direction: 'up', x: 0, y: 0 }) : v!)
    await act(async () => void (await i18n.changeLanguage(lng)))
    act(() => root.render(<Words />))
    const words = Object.entries(said).map(([k, v]) => [k, typeof v === 'function' ? v({ direction: 'up', x: 0, y: 0 }) : v!] as const)
    expect(words.map(([k]) => k).sort()).toEqual(['edge.a11yDescription.default', 'handle.ariaLabel', 'minimap.ariaLabel', 'node.a11yDescription.ariaLiveMessage', 'node.a11yDescription.default', 'node.a11yDescription.keyboardDisabled'])
    for (const [k, w] of words) {
      expect(w, k).not.toBe('')
      expect(english, `${k} in ${lng}`).not.toContain(w)
      // React Flow's own words offer to delete and move what this graph cannot.
      expect(w, k).not.toMatch(/delete|remove|arrow/i)
    }
  })
})

describe('the line key (page.md 5.1)', () => {
  const lines = [
    { id: 'l2', intent: 'i', no: 2, title: 'fonts', repository: 'r1', branch: 'feat/pdf-fonts', base: 'main', worktree: null, state: 'open' as const, standing: 'waiting' as const, handoff: null, purpose: 'Text in the PDF is searchable.' },
    { id: 'l1', intent: 'i', no: 1, title: 'offline', repository: 'r1', branch: 'feat/offline-ui', base: 'main', worktree: null, state: 'closed' as const, handoff: null },
  ]

  it('lists the lines in the order they were made, and a click picks one', () => {
    const picks: string[] = []
    act(() => root.render(withLive(<LineKey project="p" lines={lines} requests={[]} picked={null} pick={l => picks.push(l)} ends />)))
    expect([...host.querySelectorAll('[data-line]')].map(e => e.getAttribute('data-line'))).toEqual(['l1', 'l2'])
    act(() => host.querySelector<HTMLButtonElement>('[data-line="l2"] button')!.click())
    expect(picks).toEqual(['l2'])
  })

  it('folds to a few words that say the picked line, and remembers it', () => {
    act(() => root.render(withLive(<LineKey project="p" lines={lines} requests={[]} picked="l2" pick={() => {}} ends />)))
    act(() => host.querySelector<HTMLButtonElement>('[data-fold]')!.click())
    expect(host.querySelector('[data-line-key]')!.hasAttribute('data-folded')).toBe(true)
    expect(host.textContent).toContain('2 lines · only feat/pdf-fonts')
    expect(localStorage.getItem('workriver.next.line-key-folded')).toBe('1')
  })

  const draw = (ls: Line[], picked: string | null, ends = true, requests: MergeRequest[] = []) => act(async () => root.render(withLive(<LineKey project="p" lines={ls} requests={requests} picked={picked} pick={() => {}} ends={ends} />)))
  const strip = () => host.querySelector<HTMLElement>('[data-picked-line]')
  beforeEach(() => localStorage.removeItem('workriver.next.line-key-folded'))

  it('says where each line stands: an open one as read, one that is never merged ready to close', async () => {
    const at = (id: string, o: Partial<Line>): Line => ({ ...lines[1]!, id, state: 'open', branch: `feat/${id}`, ...o })
    await draw([at('a', { standing: 'working' }), at('b', { standing: 'waiting' }), at('e', { standing: 'unreviewed' }), at('c', { standing: 'ready' }), at('d', { standing: 'ready', branch: 'spike/d' }), at('f', { state: 'closed' }), at('g', { state: 'dropped' })], null)
    const stands = [...host.querySelectorAll<HTMLElement>('[data-stands]')]
    expect(stands.map(e => [...e.children].filter(w => !w.classList.contains('invisible')).map(w => w.textContent))).toEqual([['working'], ['waiting'], ['done, not reviewed'], ['ready to merge'], ['ready to close'], ['closed'], ['dropped']])
    // Each holds the room of the longest it can say: what is beside it stays where it is.
    expect(new Set(stands.map(e => e.children.length))).toEqual(new Set([6]))
  })

  it('a picked line has its strip under the key, folded or not: what it is for, its branch and base; a closed one its handoff', async () => {
    read.messages = []
    const ended = { by: 'lead', at: '2026-12-29T01:00:00Z' }
    const ls: Line[] = [lines[0]!, { ...lines[1]!, handoff: 'h1', ended }]
    await draw(ls, null)
    expect(strip()).toBeNull()
    await draw(ls, 'l2')
    expect(strip()!.textContent).toBe('fontsfeat/pdf-fonts ← mainEnd this lineText in the PDF is searchable.')
    expect(host.querySelector('[data-handoff]')).toBeNull()
    expect(read.messages, 'nothing read until its line is picked').toEqual([])
    await draw(ls, 'l1')
    await vi.waitFor(() => expect(host.querySelector('[data-handoff="line"]')!.textContent).toBe('What the line was closed withhanded over in h1'))
    expect(strip()!.textContent).toContain('Ended by the teamlead, ')
    expect(strip()!.querySelector('[data-end-line]')).toBeNull()
    act(() => host.querySelector<HTMLButtonElement>('[data-fold]')!.click())
    expect(host.querySelector('[data-handoff="line"]')).not.toBeNull()
    expect(read.messages).toEqual(['h1'])
  })

  it('the user ends a line with a reason, told that its branch is not merged; not one that has ended, nor with no team at work', async () => {
    read.dropped = []
    await draw(lines, 'l2', false)
    expect(strip()!.querySelector('[data-end-line]'), 'no team at work').toBeNull()
    await draw(lines, 'l2')
    await act(async () => strip()!.querySelector<HTMLButtonElement>('[data-end-line]')!.click())
    const dialog = () => document.querySelector<HTMLElement>('[role=dialog]')
    const end = () => dialog()!.querySelector<HTMLButtonElement>('button[type=submit]')!
    expect(dialog()!.textContent).toContain('does not merge its branch')
    expect(end().disabled, 'it needs a reason').toBe(true)
    const field = dialog()!.querySelector('textarea')!
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(field, ' we buy it instead\n')
      field.dispatchEvent(new Event('input', { bubbles: true }))
    })
    expect(end().disabled).toBe(false)
    // Ended elsewhere, or its team stopped, while it is written: said, and nothing is sent; the reason stays.
    await draw([{ ...lines[0]!, state: 'dropped' }], 'l2')
    expect([dialog()!.textContent!.includes('This line has ended.'), end().disabled]).toEqual([true, true])
    await draw(lines, 'l2', false)
    expect([dialog()!.querySelector('[data-invalid]')!.textContent, end().disabled]).toEqual(['The team is not working', true])
    await draw(lines, 'l2')
    // Refused by the service: said in the page's words, in each language, and never by a command only an agent runs.
    const said = { 'work.end_without_reason': ['Give a reason under “Why end it”.', '请在「为什么结束」里写明原因。', '「終了する理由」に理由を書いてください。'], 'work.line_over': ['This line has ended.', '这条线已经结束。', 'このラインは終了しています。'] }
    for (const [code, words] of Object.entries(said))
      for (const [n, lng] of ['en', 'zh-CN', 'ja'].entries()) {
        read.refusal = new Refused(422, { kind: 'invalid', code, params: {}, message: 'run `workriver line drop`' })
        await act(async () => void (await i18n.changeLanguage(lng)))
        await act(async () => end().click())
        expect(dialog()!.querySelector('[role=alert] span')!.textContent, `${code} in ${lng}`).toBe(words[n])
      }
    read.refusal = null
    await act(async () => void (await i18n.changeLanguage('en')))
    await act(async () => end().click())
    expect(read.dropped).toEqual([['l2', 'we buy it instead']])
    expect(dialog()).toBeNull()
  })

  it('an end that comes while a line is picked takes the button’s place, in one line; whole, with the handoff, once it is picked again', async () => {
    read.messages = []
    await draw(lines, 'l2')
    const rows = strip()!.children.length
    const over: Line = { ...lines[0]!, state: 'dropped', purpose: 'Something else now.', handoff: 'h2', ended: { by: 'user', at: '2026-12-29T01:00:00Z', why: 'we buy it instead' } }
    await draw([over], 'l2')
    const cut = strip()!.querySelector<HTMLElement>('[data-ended]')!
    expect([strip()!.querySelector('[data-end-line]'), cut.classList.contains('truncate'), cut.title, strip()!.children.length, read.messages]).toEqual([null, true, 'we buy it instead', rows, []])
    expect(cut.textContent).toMatch(/^Ended by you, .* · we buy it instead$/)
    expect(strip()!.textContent).toContain('Text in the PDF is searchable.')
    await draw([over], null)
    await draw([over], 'l2')
    expect(strip()!.querySelector('[data-ended]')!.classList.contains('truncate')).toBe(false)
    expect(strip()!.textContent).toContain('Something else now.')
    await vi.waitFor(() => expect(read.messages).toEqual(['h2']))
    // Opened again meanwhile: its end is not said any more and its room stays; the button is there.
    await draw([{ ...over, state: 'open', ended: undefined }], 'l2')
    expect([strip()!.querySelector('[data-ended]')!.classList.contains('invisible'), strip()!.querySelector('[data-end-line]') !== null]).toEqual([true, true])
    // And ended once more: that end, in the button's place.
    await draw([{ ...over, ended: { by: 'lead', at: '2026-12-30T01:00:00Z', why: 'no longer needed' } }], 'l2')
    expect([...strip()!.querySelectorAll('[data-ended]:not(.invisible)')].map(e => [e.classList.contains('truncate'), e.textContent!.split(' · ')[1]])).toEqual([[true, 'no longer needed']])
  })

  it('a handoff is shown while the close it is of stands; its room stays when the line is opened again and ended with a reason', async () => {
    read.messages = []
    const closed: Line = { ...lines[1]!, handoff: 'h3', ended: { by: 'lead', at: '2026-12-29T01:00:00Z' } }
    const handoff = () => host.querySelector('[data-handoff="line"]')
    await draw([closed], 'l1')
    await vi.waitFor(() => expect(handoff()!.textContent).toContain('handed over in h3'))
    expect(handoff()!.closest('.invisible')).toBeNull()
    for (const after of [{ ...closed, state: 'open', handoff: null, ended: undefined }, { ...closed, state: 'dropped', handoff: null, ended: { by: 'user', at: '2026-12-30T01:00:00Z', why: 'not after all' } }, { ...closed, handoff: 'h4', ended: { by: 'lead', at: '2026-12-31T01:00:00Z' } }] satisfies Line[]) {
      await draw([after], 'l1')
      expect(handoff()!.closest('.invisible'), after.state).not.toBeNull()
    }
    expect(read.messages, 'the later one is read when the line is picked again').toEqual(['h3'])
  })

  it('what a spike taught that comes while the key is drawn waits until the reader draws it again', async () => {
    const spike = (o: Partial<Line>): Line => ({ ...lines[1]!, branch: 'spike/a', ...o })
    const learned = () => [...host.querySelectorAll('[data-learned]')].map(e => [e.textContent, e.classList.contains('invisible')])
    const fold = async () => {
      await act(async () => host.querySelector<HTMLButtonElement>('[data-fold]')!.click())
      await act(async () => host.querySelector<HTMLButtonElement>('[data-line-key] button')!.click())
    }
    const old: Line = { ...lines[0]!, id: 'l3', no: 3, branch: 'spike/b', state: 'closed', handoff: 'm7' }
    await draw([spike({ state: 'open', standing: 'ready' }), old], null)
    await act(async () => {})
    expect(learned(), 'closed before the key was drawn').toEqual([['Learned: what m7 taught', false]])
    await draw([spike({ handoff: 'm8' }), old], null)
    await act(async () => {})
    expect(learned(), 'one closed meanwhile waits, and the other stays').toEqual([['Learned: what m7 taught', false]])
    await fold()
    expect(learned()).toEqual([['Learned: what m8 taught', false], ['Learned: what m7 taught', false]])
    // Opened again: it is said no more, and its room stays until then too.
    await draw([spike({ state: 'open', standing: 'ready' }), old], null)
    await act(async () => {})
    expect(learned()).toEqual([['Learned: what m8 taught', true], ['Learned: what m7 taught', false]])
    await fold()
    expect(learned()).toEqual([['Learned: what m7 taught', false]])
  })

  it('a merge asked for while the key is drawn waits until the reader draws it again; one that is there changes its word in its own room', async () => {
    const ask = (id: string, o: Partial<MergeRequest> = {}): MergeRequest => ({ id, line: 'l2', intent: 'i', repository: 'r', branch: 'feat/pdf-fonts', head_sha: 'c'.repeat(40), state: 'requested', result: null, shows: { implementations: [], reviews: [], findings: {} } as never, ...o })
    const result = (outcome: NonNullable<MergeRequest['result']>['outcome']) => ({ result: { repository: 'r', request_sha: 'c'.repeat(40), outcome } })
    const said = () => [...host.querySelectorAll('[data-result]')].map(e => [...e.children].filter(w => !w.classList.contains('invisible')).map(w => w.textContent).join())
    await draw(lines, null, true, [ask('m1')])
    expect(said(), 'asked for before the key was drawn').toEqual(['requested'])
    for (const [now, word] of [[result({ merged: { sha: 'd4958ffd00', how: 'other' } }), 'merged d4958ff'], [result({ failed: { note: 'a conflict' } }), 'failed'], [{ state: 'withdrawn' }, 'withdrawn']] as [Partial<MergeRequest>, string][]) {
      await draw(lines, null, true, [ask('m1', now), ask('m2')])
      expect(said()).toEqual([word])
      expect(host.querySelector('[data-result]')!.children, 'the room of each it can say').toHaveLength(4)
    }
    act(() => host.querySelector<HTMLButtonElement>('[data-fold]')!.click())
    act(() => host.querySelector<HTMLButtonElement>('[data-line-key] button')!.click())
    expect(said()).toEqual(['withdrawn', 'requested'])
  })

  it('one_read_for_the_handoffs_of_120_closed_spikes_and_none_on_unfolding', async () => {
    const spikes = Array.from({ length: 120 }, (_, k) => ({ id: `s${k}`, intent: 'i', no: k + 1, title: `spike ${k}`, repository: 'r1', branch: `spike/s${k}`, base: 'main', worktree: null, state: 'closed' as const, handoff: `m${k}` }))
    read.beginnings = []
    act(() => root.render(withLive(<LineKey project="p" lines={spikes} requests={[]} picked={null} pick={() => {}} ends />)))
    await act(async () => {})
    expect(read.beginnings, 'one read of the key, of every handoff it shows').toHaveLength(1)
    expect(read.beginnings[0]).toHaveLength(120)
    expect(host.textContent).toContain('Learned: what m0 taught')
    // Folded and opened, and opened whole: nothing read again.
    act(() => host.querySelector<HTMLButtonElement>('[data-fold]')!.click())
    act(() => host.querySelector<HTMLButtonElement>('[data-line-key] button')!.click())
    await act(async () => {})
    const more = host.querySelector<HTMLButtonElement>('[data-more]')
    if (more) act(() => more.click())
    await act(async () => {})
    expect(read.beginnings).toHaveLength(1)
  })
})

it('shows only the finished team’s current handoff, even when the old message survives reopening', async () => {
  const drawTeam = async (state: string, handoff: string) => {
    const intent = { id: 'i', no: 1, state: 'delegated', goal: 'Export', brief: null }
    const parts = { intent, team: { state, handoff } } as IntentOne
    await act(async () => root.render(withLive(<Flow address={{ kind: 'intent', project: 'p', intent: 'i' }} parts={parts} />)))
    return host.querySelector('[data-handoff="team"]')?.textContent
  }
  expect(await drawTeam('finished', 'first')).toContain('handed over in first')
  expect(await drawTeam('working', 'first')).toBeUndefined()
  expect(await drawTeam('finished', 'second')).toContain('handed over in second')
})
