// The flow's nodes and edges as React Flow takes them (page.md 5.1). A node object is made again
// only when what it shows or where it is changed: React Flow draws again only the nodes whose
// object is new, so a task's change redraws its node and nothing else.
import { Position, type Edge, type Node, type NodeHandle } from '@xyflow/react'
import type { Agent, TaskRow } from '../api/wire'
import type { LooseCommit } from './commits'
import { H, W, asksUser, factsKey, lineMark, look, taskName, type NodeFacts, type Positions, type Shape } from './graph'
import type { Picture } from './laid'

export type TaskNodeData = NodeFacts & { task: string }
export type FlowNode = Node<TaskNodeData, 'task'>

/** What a node needs besides its task. */
export interface Around {
  intentNo: number
  /** A line's branch, by its id; null while the line is not read yet. */
  branchOf: (line: string) => string | null
  /** The intent's live agents, by id: a node with one carries its mark until its task ends. */
  agents: ReadonlyMap<string, Agent>
  picked: string | null
  pickedLine: string | null
  /** What a node is called to a screen reader ("task"), in the page's language. */
  nodeRole: string
}

/** `asking`: the ids of the gates that wait for the user. */
export function factsOf(t: TaskRow, a: Around, asking: ReadonlySet<string>): NodeFacts {
  const l = look(t.state)
  // Ended work has no agent's mark, and only the task under way is what a working agent is at.
  const agent = t.agent && l !== 'done' && l !== 'dropped' ? a.agents.get(t.agent) : undefined
  return {
    name: taskName(a.intentNo, t),
    title: t.title,
    kind: t.kind,
    subkind: t.subkind,
    choice: t.choice,
    untested: t.untested === true,
    look: l,
    waits: t.state === 'doing' && t.after.some(x => asking.has(x)),
    branch: a.branchOf(t.line),
    agent: agent ? { name: agent.name, working: l === 'doing' && agent.state === 'working' } : null,
    blind: t.blind,
    picked: a.picked === t.id,
    mark: lineMark(t, a.pickedLine),
  }
}

/**
 * Where a node's two handles are (TaskNode draws them: the target on top, the source below, as
 * React Flow's base.css places them: a 5 px square centred on the edge). React Flow draws every
 * node whose handles it has not measured, in view or not, so that it can measure them; given
 * here, the first draw is of the nodes in view alone, as every later one.
 */
const HANDLES: NodeHandle[] = [
  { id: null, type: 'target', position: Position.Top, x: W / 2 - 2.5, y: -2.5, width: 5, height: 5 },
  { id: null, type: 'source', position: Position.Bottom, x: W / 2 - 2.5, y: H - 2.5, width: 5, height: 5 },
]

/** The nodes made last, by task id, with the task each showed and where: kept between draws. */
export type NodeCache = Map<string, { key: string; node: FlowNode; task?: TaskRow }>

/** The node `id` at `p`: the one of `cache` when it shows the same there. */
function nodeAt(id: string, p: { x: number; y: number }, facts: NodeFacts, role: string, cache: NodeCache, task?: TaskRow): FlowNode {
  const key = `${p.x},${p.y}|${factsKey(facts)}|${role}`
  const had = cache.get(id)
  const node: FlowNode = had?.key === key ? had.node : { id, type: 'task', position: p, width: W, height: H, handles: HANDLES, data: { ...facts, task: id }, draggable: false, connectable: false, selectable: false, domAttributes: { 'aria-roledescription': role } }
  cache.set(id, { key, node, task })
  return node
}

/** The nodes of the tasks that have a place in `pos`, each the one of `cache` when unchanged. */
export function nodesOf(tasks: readonly TaskRow[], pos: Positions, a: Around, cache: NodeCache): FlowNode[] {
  const out: FlowNode[] = []
  const seen = new Set<string>()
  const asking = new Set(tasks.filter(asksUser).map(t => t.id))
  for (const t of tasks) {
    const p = pos.get(t.id)
    if (!p) continue // a new task: drawn once the worker placed it
    seen.add(t.id)
    out.push(nodeAt(t.id, p, factsOf(t, a, asking), a.nodeRole, cache, t))
  }
  for (const id of cache.keys()) if (!seen.has(id)) cache.delete(id)
  return out
}

/** Loose commits side by side, or one under another, before the next row or column. */
const LOOSE = 6

/**
 * The nodes of the commits that are no task's: under the laid out tasks when those are wider than
 * high, else at their right, so near the corner the flow opens at. They are not in the layout:
 * they come after it, and no task moves for them.
 */
export function looseNodes(loose: readonly LooseCommit[], pos: Positions, a: Around, cache: NodeCache): FlowNode[] {
  if (pos.size === 0) return []
  const xs = [...pos.values()].map(p => p.x), ys = [...pos.values()].map(p => p.y)
  const [left, right, top, bottom] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)]
  const wide = right - left > bottom - top
  return loose.map((c, i) => {
    const facts: NodeFacts = { name: c.hash.slice(0, 8), title: c.subject, kind: 'implement', untested: false, look: c.quiet ? 'quiet' : 'loose', waits: false, branch: a.branchOf(c.line), agent: null, blind: false, picked: a.picked === c.hash, mark: lineMark(c, a.pickedLine) }
    const [row, col] = wide ? [Math.floor(i / LOOSE), i % LOOSE] : [i % LOOSE, Math.floor(i / LOOSE)]
    return nodeAt(c.hash, { x: (wide ? left : right + W + 56) + col * (W + 24), y: (wide ? bottom + H + 56 : top) + row * (H + 24) }, facts, a.nodeRole, cache)
  })
}

/** How an edge is drawn, by the work it leads into: flowed (done), flowing (under way; `waits`: it waits for the user there), or neither. */
const edgeLook = (from: TaskRow, to: TaskRow) => {
  if (to.state === 'doing') return asksUser(from) && to.after.includes(from.id) ? 'waits' : 'flowing'
  return look(to.state) === 'done' ? 'flowed' : 'none'
}

export type EdgeCache = Map<string, Edge>

/** What an edge is called to a screen reader, in the page's language. */
export interface EdgeWords {
  /** "dependency" */
  role: string
  /** "i14#3 comes after i14#1"; `main`: that is its main prerequisite. */
  label: (before: TaskRow, after: TaskRow, main: boolean) => string
}

/** The edges of the picture's shape between placed nodes, each the one of `cache` when unchanged. */
export function edgesOf(shape: Shape, byId: ReadonlyMap<string, TaskRow>, pos: Positions, pickedLine: string | null, words: EdgeWords, cache: EdgeCache): Edge[] {
  const out: Edge[] = []
  const seen = new Set<string>()
  for (const [a, b] of shape.edges) {
    const ta = byId.get(a), tb = byId.get(b)
    if (!pos.has(a) || !pos.has(b) || !ta || !tb) continue
    const id = `${a}>${b}`
    const dim = pickedLine !== null && !(ta.line === pickedLine && tb.line === pickedLine)
    // A gate put before a task is not its main one, though it may be its only one.
    const main = tb.after[0] === a && ta.blocks !== b
    const className = `flow-edge ${edgeLook(ta, tb)}${main ? '' : ' also'}${dim ? ' dim' : ''}`
    const ariaLabel = words.label(ta, tb, main)
    seen.add(id)
    const had = cache.get(id)
    if (had && had.className === className && had.ariaLabel === ariaLabel && had.domAttributes?.['aria-roledescription'] === words.role) {
      out.push(had)
      continue
    }
    const e: Edge = { id, source: a, target: b, className, ariaLabel, focusable: false, selectable: false, domAttributes: { 'aria-roledescription': words.role } }
    cache.set(id, e)
    out.push(e)
  }
  for (const id of cache.keys()) if (!seen.has(id)) cache.delete(id)
  return out
}

/**
 * What the flow draws of a picture: the picture decides which nodes and edges are drawn (its
 * tasks at its places, the edges of the shape it was laid out for), the old picture whole until a
 * new one replaces it. The live read gives only each drawn task's state and facts: a task the
 * picture does not hold waits for the next layout, and one the read no longer has keeps what it
 * last showed until then.
 */
export function drawingOf(picture: Picture | null, tasks: readonly TaskRow[], a: Around, words: EdgeWords, caches: { nodes: NodeCache; edges: EdgeCache }): { nodes: FlowNode[]; edges: Edge[] } {
  if (!picture) return { nodes: [], edges: [] }
  const byId = new Map<string, TaskRow>()
  for (const t of tasks) if (picture.pos.has(t.id)) byId.set(t.id, t)
  for (const id of picture.shape.ids) {
    const last = caches.nodes.get(id)?.task
    if (!byId.has(id) && last) byId.set(id, last)
  }
  return { nodes: nodesOf([...byId.values()], picture.pos, a, caches.nodes), edges: edgesOf(picture.shape, byId, picture.pos, a.pickedLine, words, caches.edges) }
}
