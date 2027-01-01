// An intent's flow (page.md 5.1): a node per task, edges for prerequisites, reviews, findings and given outputs.
//
// Only a change to the set of tasks or the pairs connected by edges needs a new layout.
// A task's state, title, agent or line changes how its node is drawn, never where it is.
import type { TaskRow, TaskState } from '../api/wire'

/** A node's size on the graph: P0's width; taller than P0's 50 px for its name, its title on
 *  two lines and its branch. */
export const W = 168
export const H = 64

/** The graph's shape: its tasks' ids and its edges `[before, after]`, both sorted. */
export interface Shape {
  ids: string[]
  edges: [string, string][]
  /** Candidate given edges, reduced in the layout worker. */
  given?: [string, string][]
}

const byText = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0)

/**
 * The shape of `tasks` as a set: an edge only between two tasks of the graph, each once; ids and
 * edges sorted, so that the same tasks and dependencies read in another order are the same shape,
 * with the same key and the same layout.
 */
export function shapeOf(tasks: readonly TaskRow[]): Shape {
  const ids = [...new Set(tasks.map(t => t.id))].sort(byText)
  const known = new Set(ids)
  const edges = new Map<string, [string, string]>()
  const given = new Map<string, [string, string]>()
  function add(pairs: typeof edges, source: string, target: string) {
    if (source !== target && known.has(source) && known.has(target)) pairs.set(`${source}>${target}`, [source, target])
  }
  for (const t of tasks) {
    for (const a of t.after) add(edges, a, t.id)
    if (t.blocks) add(edges, t.id, t.blocks)
    if (t.review_of) add(edges, t.review_of, t.id)
    for (const a of t.finding_sources ?? []) add(edges, a, t.id)
    for (const a of t.given_sources ?? []) add(given, a, t.id)
  }
  const sorted = (pairs: typeof edges) => [...pairs.keys()].sort(byText).map(k => pairs.get(k)!)
  for (const key of given.keys()) if (edges.has(key)) given.delete(key)
  return { ids, edges: sorted(edges), given: sorted(given) }
}

/** The same worker input has the same key, regardless of row order. */
export function shapeKey(s: Shape): string {
  return JSON.stringify([s.ids, s.edges, s.given ?? []])
}

/** Where each node's top left corner is, by task id. */
export type Positions = Map<string, { x: number; y: number }>

/** The name the page draws for a task's id (page.md 3.4, decision 128): `i14#5`. */
export const taskName = (intentNo: number, t: Pick<TaskRow, 'no'>) => `i${intentNo}#${t.no}`

/** How a state is drawn: water done, amber under way, violet waiting for the user, neutral not started; a commit that is no task's: `loose`, a gap to close, or `quiet`, none yet. */
export type Look = 'done' | 'doing' | 'you' | 'todo' | 'dropped' | 'loose' | 'quiet'

export function look(state: TaskState): Look {
  switch (state) {
    case 'delivered':
    case 'answered':
      return 'done'
    case 'doing':
      return 'doing'
    case 'waiting':
      return 'you'
    case 'dropped':
      return 'dropped'
    case 'todo':
      return 'todo'
    default:
      // The service's own states: one it does not send is its fault, thrown to the row's boundary.
      throw new Error(`a task state the service does not send: ${state satisfies never}`)
  }
}

/** A gate that waits for the user, which a task under way may come after. */
export const asksUser = (t: Pick<TaskRow, 'kind' | 'state'>) => t.kind === 'gate' && t.state === 'waiting'

/** A branch as a node shows it, cut from the left when long: `…/offline-ui`. */
export function branchTail(branch: string, max = 22): string {
  if (branch.length <= max) return branch
  const cut = branch.slice(branch.length - (max - 1))
  const slash = cut.indexOf('/')
  return `…${slash >= 0 && slash < cut.length - 1 ? cut.slice(slash) : cut}`
}

/** What one node shows, all of it: two nodes with equal keys draw the same. */
export type NodeFacts = {
  name: string
  title: string
  kind: TaskRow['kind']
  subkind?: string
  choice?: boolean
  /** Delivered work with no check run. */
  untested: boolean
  look: Look
  /** Under way, and waiting for the user: a gate it comes after waits. */
  waits: boolean
  branch: string | null
  agent: { name: string; working: boolean } | null
  blind: boolean
  picked: boolean
  /** Of the line picked in the key (its 2 px ink frame), or dimmed for another line's. */
  mark: 'line' | 'dim' | null
}

export const factsKey = (f: NodeFacts) => JSON.stringify(f)

/** How a node stands to the line picked in the key: none picked, none of it shows a mark. */
export function lineMark(t: Pick<TaskRow, 'line'>, pickedLine: string | null): NodeFacts['mark'] {
  if (pickedLine === null) return null
  return t.line === pickedLine ? 'line' : 'dim'
}
