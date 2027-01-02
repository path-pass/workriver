// Whose the commits of an intent's lines are, when they are read, and the node of one that is no
// task's (page.md 5.1, 5.1b).
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { Refused, Unreachable } from '../api/client'
import { Live } from '../api/live'
import { LiveContext } from '../api/useLive'
import type { Commit, Line, LineCode, TaskRow } from '../api/wire'
import { commitsOf, looseOf, ownersOf, useCommits, type Commits, type TaskCommits } from './commits'
import type { Positions } from './graph'
import { looseNodes, type NodeCache } from './nodes'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const got = vi.hoisted(() => ({ asked: [] as string[], lines: {} as Record<string, unknown> }))
const cutOff = (line: string) => ({ line, copy: { state: 'none' }, machine: { id: 'm', name: 'nas', link: { state: 'cut_off', since_ms: 1 } } }) as LineCode
vi.mock('../api/calls', () => ({
  lineCode: async (line: string) => cutOff(line),
  lineCommits: async (line: string) => {
    got.asked.push(line)
    const answer = got.lines[line]
    if (answer instanceof Error) throw answer
    return { line, commits: answer ?? [], more_commits: false }
  },
}))

const task = (no: number, o: Partial<TaskRow> = {}): TaskRow => ({ id: `t${no}`, intent: 'i', no, line: 'l1', kind: 'implement', title: `task ${no}`, state: 'todo', agent: null, blind: false, after: [], ...o })
const commit = (hash: string, named: string | null = null, o: Partial<Commit> = {}): Commit => ({ hash, subject: `subject ${hash}`, author: 'a', date: '2026-12-29', task: named, changed: { merge: false, files: 1, add: 2, del: 3, paths: [`${hash}.rs`] }, ...o })
const line = (id: string, o: Partial<Line> = {}) => ({ id, branch: `feat/${id}`, repository: 'r1', state: 'open', title: id, ...o }) as Line
const refused = (code: string) => new Refused(422, { kind: 'invalid', code, message: code } as never)
const read = (of: Record<string, Commit[] | Refused>): Commits => new Map(Object.entries(of).map(([id, r]) => [id, r instanceof Refused ? { error: r } : { items: r, more: false }]))

describe('whose a commit is', () => {
  const rows = [task(1), task(2, { linked: ['c3', 'c4'] })]
  const owner = ownersOf(rows, 14)

  it('the task its message names, in this intent alone; one linked by hand is that task’s, whatever its message says', () => {
    expect(owner(commit('c1', 'i14#1'))).toEqual({ task: 't1', byHand: false })
    expect(owner(commit('c2', 'i9#1')), 'another intent’s').toBeNull()
    expect(owner(commit('c2', 'i14#7')), 'a task that is not there').toBeNull()
    expect(owner(commit('c2'))).toBeNull()
    expect(owner(commit('c3', 'i14#1'))).toEqual({ task: 't2', byHand: true })
    expect(owner(commit('c4'))).toEqual({ task: 't2', byHand: true })
  })

  it('a task’s are the oldest first, each once, of every line read; one of no task is loose, but not a merge that names none', () => {
    // As the service gives them: the newest first.
    const merge = { changed: { merge: true, files: 9, add: 0, del: 0, paths: [] } }
    const all = read({ l1: [commit('c4'), commit('m2', 'i14#7', merge), commit('m1', null, merge), commit('c2'), commit('c1', 'i14#1')], l2: [commit('c5', 'i14#1'), commit('c1', 'i14#1'), commit('c2')] })
    const of = (t: TaskRow) => (commitsOf(t, all, owner) as TaskCommits).items.map(c => [c.hash, c.byHand])
    expect(of(rows[0]!)).toEqual([['c1', false], ['c5', false]])
    expect(of(rows[1]!)).toEqual([['c4', true]])
    expect(looseOf(all, owner, rows).map(c => [c.hash, c.line])).toEqual([['c2', 'l1'], ['m2', 'l1']])
  })

  it('a line not read yet, and one that cannot be read, are not a line with no commits', () => {
    expect(commitsOf(rows[0], undefined, owner)).toBeUndefined()
    expect(commitsOf(rows[0], read({ l2: [] }), owner)).toBeUndefined()
    const why = refused('diff.unreadable')
    expect(commitsOf(rows[0], read({ l1: why }), owner)).toEqual({ error: why })
    expect(commitsOf(rows[0], read({ l1: [] }), owner)).toEqual({ items: [], more: false })
  })

  it('an id linked by hand that is no commit of a line shows nowhere, and the one that was meant stays no task’s', () => {
    const rows = [task(1, { linked: ['c9'] })]
    const all = read({ l1: [commit('c8')] })
    const owner = ownersOf(rows, 14)
    expect(commitsOf(rows[0], all, owner)).toEqual({ items: [], more: false })
    expect(looseOf(all, owner, rows).map(c => c.hash)).toEqual(['c8'])
  })

  describe('one linked by hand counts where the line of the task it was linked to has it', () => {
    const [a, b] = [task(1, { line: 'l1', linked: ['c1'] }), task(2, { line: 'l2' })]
    const whose = (lines: Record<string, Commit[] | Refused>, rows: TaskRow[] = [a, b]) => {
      const [all, owner] = [read(lines), ownersOf(rows, 14)]
      const of = (t: TaskRow) => { const made = commitsOf(t, all, owner); return made && 'items' in made ? made.items.map(c => [c.hash, c.byHand]) : made && 'error' }
      return { of: rows.map(of), loose: looseOf(all, owner, rows).map(c => c.hash) }
    }

    it('not where another line alone has it: there it is whose its message says, or no task’s', () => {
      expect(whose({ l1: [], l2: [commit('c1')] })).toEqual({ of: [[], []], loose: ['c1'] })
      expect(whose({ l1: [commit('c3', 'i14#1')], l2: [commit('c1', 'i14#2')] })).toEqual({ of: [[['c3', false]], [['c1', false]]], loose: [] })
    })

    it('nor while its own line cannot be read', () => {
      expect(whose({ l1: refused('diff.not_arrived'), l2: [commit('c1')] })).toEqual({ of: ['error', []], loose: ['c1'] })
    })

    it('of lines that stand on one another, whichever is read first', () => {
      const stacked = { l1: [commit('c1')], l2: [commit('c2', 'i14#2'), commit('c1')] }
      expect(whose(stacked)).toEqual({ of: [[['c1', true]], [['c2', false]]], loose: [] })
      expect(whose(stacked, [task(1, { line: 'l1' }), task(2, { line: 'l2', linked: ['c1'] })])).toEqual({ of: [[], [['c1', true], ['c2', false]]], loose: [] })
    })

    it('a line that was not read, as a closed one is not for the flow, says nothing against it', () => {
      expect(whose({ l2: [commit('c1')] })).toEqual({ of: [undefined, []], loose: [] })
    })
  })
})

describe('when they are read', () => {
  let root: Root, host: HTMLDivElement, live: Live, seen: Commits | undefined
  beforeEach(() => {
    host = document.createElement('div')
    root = createRoot(host)
    live = new Live({ hidden: () => false }, () => 0)
    got.asked.splice(0)
    got.lines = {}
    seen = undefined
  })
  afterEach(() => act(() => root.unmount()))
  function Probe({ lines, rows }: { lines: Line[]; rows: TaskRow[] | undefined }) {
    seen = useCommits('i', lines, rows)
    return null
  }
  const draw = (lines: Line[], rows: TaskRow[] | undefined) => act(async () => {
    root.render(<LiveContext.Provider value={live}><Probe lines={lines} rows={rows} /></LiveContext.Provider>)
    await new Promise(r => setTimeout(r, 230))
  })

  it('the lines, once their tasks are read; again when code arrives or a line’s branch or base changes, not when a task changes', async () => {
    const lines = [line('l1')]
    await draw(lines, undefined)
    expect(got.asked).toEqual([])
    got.lines.l1 = [commit('c1')]
    await draw(lines, [task(1, { state: 'doing' })])
    expect(got.asked).toEqual(['l1'])
    expect(seen?.get('l1')).toEqual({ items: [commit('c1')], more: false })
    await draw(lines, [task(1, { state: 'delivered', title: 'another', linked: ['c1'] })])
    expect(got.asked).toEqual(['l1'])
    got.lines.l1 = [commit('c2'), commit('c1')]
    act(() => live.notice({ kinds: ['code'] }))
    await draw(lines, [task(1, { state: 'delivered' })])
    expect(got.asked).toEqual(['l1', 'l1'])
    expect(seen?.get('l1')).toEqual({ items: [commit('c2'), commit('c1')], more: false })
    await draw([line('l1', { branch: 'feat/new' })], [task(1, { state: 'delivered' })])
    expect(got.asked).toHaveLength(3)
    await draw([line('l1', { branch: 'feat/new', base: 'next' })], [task(1, { state: 'delivered' })])
    expect(got.asked).toHaveLength(4)
  })

  it('with no line to read there are none, once the tasks are read', async () => {
    await draw([], undefined)
    expect(seen).toBeUndefined()
    await draw([], [task(1)])
    expect(seen).toEqual(new Map())
    expect(got.asked).toEqual([])
  })

  it('a line the service refuses is that line’s alone; no answer at all keeps what was shown', async () => {
    const why = refused('diff.unreadable')
    got.lines = { l1: why, l2: [commit('c1')] }
    await draw([line('l1'), line('l2')], [task(1)])
    const was = { l1: { error: why }, l2: { items: [commit('c1')], more: false } }
    expect(Object.fromEntries(seen!)).toEqual(was)
    got.lines = { l1: new Unreachable('lost') }
    act(() => live.notice({ kinds: ['code'] }))
    await draw([line('l1'), line('l2')], [task(1)])
    expect(got.asked).toHaveLength(3)
    expect(Object.fromEntries(seen!)).toEqual(was)
  })

  it('of a line whose code has not arrived, what is known of that comes with it; its machine’s state is news for it', async () => {
    const why = refused('diff.not_arrived')
    got.lines = { l1: why }
    await draw([line('l1')], [task(1)])
    expect(seen?.get('l1')).toEqual({ error: why, there: cutOff('l1') })
    act(() => live.notice({ kinds: ['projects'] }))
    await draw([line('l1')], [task(1)])
    expect(got.asked).toEqual(['l1', 'l1'])
  })
})

describe('whether a commit of no task is a gap to close', () => {
  const quiet = (...rows: TaskRow[]) => looseOf(read({ l1: [commit('c1')] }), () => null, rows).map(c => c.quiet)
  const [handedIn, doing] = [{ state: 'delivered' }, { state: 'doing' }] as const

  it('not before a task of its line was handed in, nor while one is under way', () => {
    expect(quiet()).toEqual([true])
    expect(quiet(task(1), task(2, { state: 'dropped' }))).toEqual([true])
    expect(quiet(task(1, doing))).toEqual([true])
    expect(quiet(task(1, handedIn), task(2, doing))).toEqual([true])
    expect(quiet(task(1, handedIn))).toEqual([false])
    expect(quiet(task(1, handedIn), task(2), task(3, { state: 'dropped' }))).toEqual([false])
  })

  it('by the tasks that can hand in commits alone: no review, no gate', () => {
    expect(quiet(task(1, { kind: 'review', ...handedIn }), task(2, { kind: 'gate', state: 'answered' }))).toEqual([true])
    expect(quiet(task(1, handedIn), task(2, { kind: 'review', ...doing }), task(3, { kind: 'gate', state: 'waiting' }))).toEqual([false])
    expect(quiet(task(1, { kind: 'design', ...handedIn }))).toEqual([false])
  })

  it('by those of its own line', () => {
    const all = read({ l1: [commit('c1')], l2: [commit('c2')] })
    const rows = [task(1, handedIn), task(2, { line: 'l2', ...handedIn }), task(3, { line: 'l2', ...doing })]
    expect(looseOf(all, ownersOf(rows, 14), rows).map(c => [c.hash, c.quiet])).toEqual([['c1', false], ['c2', true]])
  })
})

describe('the node of a commit that is no task’s', () => {
  const pos: Positions = new Map([['t1', { x: 0, y: 0 }], ['t2', { x: 200, y: 120 }]])
  const around = { intentNo: 14, branchOf: (l: string) => `feat/${l}`, agents: new Map(), picked: null as string | null, pickedLine: null as string | null, nodeRole: 'task' }
  const loose = [{ ...commit('0123456789abcdef'), line: 'l1', quiet: false }, { ...commit('fedcba9876543210'), line: 'l2', quiet: true }]

  it('stands beside the tasks, which keep their places, with its short id, subject and branch, and no line', () => {
    const nodes = looseNodes(loose, pos, around, new Map())
    expect(nodes.map(n => [n.id, n.data.name, n.data.title, n.data.branch, n.data.look])).toEqual([
      ['0123456789abcdef', '01234567', 'subject 0123456789abcdef', 'feat/l1', 'loose'],
      ['fedcba9876543210', 'fedcba98', 'subject fedcba9876543210', 'feat/l2', 'quiet'],
    ])
    // Wider than high: under them; higher than wide: at their right.
    expect(nodes.map(n => n.position)).toEqual([{ x: 0, y: 240 }, { x: 192, y: 240 }])
    const high: Positions = new Map([['t1', { x: 0, y: 0 }], ['t2', { x: 0, y: 120 }]])
    expect(looseNodes(loose, high, around, new Map()).map(n => n.position)).toEqual([{ x: 224, y: 0 }, { x: 224, y: 88 }])
  })

  it('waits for the first task to have a place', () => {
    expect(looseNodes(loose, new Map(), around, new Map())).toEqual([])
  })

  it('is drawn again only when what it shows changes; picked and dimmed as a task’s is', () => {
    const cache: NodeCache = new Map()
    const before = looseNodes(loose, pos, around, cache)
    expect(looseNodes(loose, pos, around, cache).map((n, i) => n === before[i])).toEqual([true, true])
    const after = looseNodes(loose, pos, { ...around, picked: loose[0]!.hash, pickedLine: 'l1' }, cache)
    expect(after.map(n => [n.data.picked, n.data.mark])).toEqual([[true, 'line'], [false, 'dim']])
    const again = looseNodes(loose, pos, { ...around, picked: loose[1]!.hash, pickedLine: 'l1' }, cache)
    expect([again[0] === after[0], again[1] === after[1]]).toEqual([false, false])
    expect(looseNodes([loose[1]!], pos, { ...around, picked: loose[1]!.hash, pickedLine: 'l1' }, cache)).toHaveLength(1)
  })
})
