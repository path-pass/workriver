// The flow's layout and its nodes (page.md 5.1, 21.7's P3): the layout runs in the worker only
// when the graph's shape changes; a task's change makes its node's object again and no other,
// so React Flow draws that node again and nothing else; a picked line marks its nodes and dims
// the rest, and nothing moves. The worker is replaced by a fake layouter that counts its calls.
import { act, useMemo, useRef } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import type { Task } from '../api/types'
import { shapeOf, type Shape } from './graph'
import { lay, type Placed } from './layout'
import { Hub } from '../api/live'
import { HubContext } from '../api/useLive'
import { LayouterContext, useLaidOut, type Layouter } from './laid'
import { LineKey } from './LineKey'
import { nodesOf, type FlowNode, type NodeCache } from './nodes'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

// The key's reads: the project's repositories (one, `r1`), and no message.
vi.mock('../api/calls', () => ({
  project: async () => ({ project: { id: 'p' }, repositories: [{ id: 'r1', project: 'p', name: 'app', source: { kind: 'remote', url: 'x' }, state: 'active' }] }),
  beginnings: async () => [],
}))
const hub = new Hub({ hidden: () => false }, () => 0, () => {})
const withHub = (n: React.ReactNode) => <HubContext.Provider value={hub}>{n}</HubContext.Provider>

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

const task = (no: number, o: Partial<Task> = {}): Task => ({ id: `t${no}`, intent: 'i', no, line: 'l1', kind: 'implement', title: `task ${no}`, state: 'todo', agent: null, blind: false, after: [], ...o })

/** A layouter whose answers the test lets go, one by one; it counts what it was asked. */
class Fake implements Layouter {
  asked: Shape[] = []
  private open: (() => void)[] = []
  lay(shape: Shape): Promise<Placed> {
    this.asked.push(shape)
    return new Promise(ok => this.open.push(() => ok(lay(shape))))
  }
  async answer() {
    await act(async () => {
      for (const f of this.open.splice(0)) f()
    })
  }
}

/** What a draw of the flow gave: its nodes (the objects React Flow is handed). */
let drawn: FlowNode[] = []

function Probe({ tasks, pickedLine = null }: { tasks: Task[]; pickedLine?: string | null }) {
  const shape = useMemo(() => shapeOf(tasks), [tasks])
  const { laid } = useLaidOut(shape)
  const cache = useRef<NodeCache>(new Map())
  drawn = laid ? nodesOf(tasks, laid.pos, { intentNo: 14, branchOf: l => `feat/${l}`, agents: new Map(), picked: null, pickedLine }, cache.current) : []
  return null
}

function draw(fake: Fake, tasks: Task[], pickedLine: string | null = null) {
  act(() =>
    root.render(
      <LayouterContext.Provider value={() => fake}>
        <Probe tasks={tasks} pickedLine={pickedLine} />
      </LayouterContext.Provider>,
    ),
  )
}

const three = () => [task(1), task(2, { after: ['t1'] }), task(3, { after: ['t1'], line: 'l2' })]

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
    const placed = new Map(lay(shapeOf([task(1), task(2), task(3, { after: ['t1'] }), task(4, { after: ['t3', 't2'] })])).map(([id, x, y]) => [id, { x, y }]))
    expect(placed.get('t1')!.y).toBe(placed.get('t2')!.y)
    expect(placed.get('t3')!.y).toBeGreaterThan(placed.get('t1')!.y)
    expect(placed.get('t4')!.y).toBeGreaterThan(placed.get('t3')!.y)
  })
})

describe('the line key (page.md 5.1)', () => {
  const lines = [
    { id: 'l2', intent: 'i', no: 2, title: 'fonts', repository: null, branch: 'feat/pdf-fonts', state: 'open' as const, handoff: null },
    { id: 'l1', intent: 'i', no: 1, title: 'offline', repository: null, branch: 'feat/offline-ui', state: 'closed' as const, handoff: null },
  ]

  it('lists the lines in the order they were made, and a click picks one', () => {
    const picks: string[] = []
    localStorage.removeItem('workriver.next.line-key-folded')
    act(() => root.render(withHub(<LineKey project="p" lines={lines} requests={[]} picked={null} pick={l => picks.push(l)} />)))
    expect([...host.querySelectorAll('[data-line]')].map(e => e.getAttribute('data-line'))).toEqual(['l1', 'l2'])
    act(() => host.querySelector<HTMLButtonElement>('[data-line="l2"] button')!.click())
    expect(picks).toEqual(['l2'])
  })

  it('folds to a few words that say the picked line, and remembers it', () => {
    localStorage.removeItem('workriver.next.line-key-folded')
    act(() => root.render(withHub(<LineKey project="p" lines={lines} requests={[]} picked="l2" pick={() => {}} />)))
    act(() => host.querySelector<HTMLButtonElement>('[data-fold]')!.click())
    expect(host.querySelector('[data-line-key]')!.hasAttribute('data-folded')).toBe(true)
    expect(host.textContent).toContain('2 lines · only feat/pdf-fonts')
    expect(localStorage.getItem('workriver.next.line-key-folded')).toBe('1')
  })
})
