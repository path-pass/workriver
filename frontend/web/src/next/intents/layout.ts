// Where each task of an intent's flow sits (page.md 5.1): top to bottom, a task that depends on
// nothing at the top and every task below everything it comes after; lines play no part.
//
// P0's choice (the measurement on 1,500 nodes and 120 lines, in a worker): @dagrejs/dagre with
// the longest-path ranker, which packs nodes towards the sinks, so the edges go in reversed and
// the direction is bottom to top: the roots end on the first rank. Run in the layout's worker
// (layout.worker.ts), never on the page's thread.
import { graphlib, layout as place } from '@dagrejs/dagre'
import { H, W, type Shape } from './graph'

/** Each node's top left corner, by id, as `[id, x, y]` (what the worker sends back). */
export interface Placed {
  positions: [string, number, number][]
  edges: Shape['edges']
}

/** Remove a given edge only while another path still reaches its target. The sorted
 * candidate order keeps the result stable even when old records contain a cycle. */
export function visibleEdges(shape: Shape): Shape['edges'] {
  if (!shape.given?.length) return shape.edges
  const incoming = new Map(shape.ids.map(id => [id, new Set<string>()]))
  const outDegree = new Map<string, number>()
  for (const [from, to] of [...shape.edges, ...shape.given]) {
    incoming.get(to)!.add(from)
    outDegree.set(from, (outDegree.get(from) ?? 0) + 1)
  }
  const kept = [...shape.edges]
  for (const edge of shape.given) {
    const [from, to] = edge
    const before = incoming.get(to)!
    if (before.size > 1 && outDegree.get(from)! > 1) {
      before.delete(from)
      const seen = new Set([to])
      const pending = [...before]
      while (pending.length && !seen.has(from)) {
        const id = pending.pop()!
        if (seen.has(id)) continue
        seen.add(id)
        for (const parent of incoming.get(id)!) pending.push(parent)
      }
      if (seen.has(from)) {
        outDegree.set(from, outDegree.get(from)! - 1)
        continue
      }
      before.add(from)
    }
    kept.push(edge)
  }
  return kept
}

export function lay(shape: Shape): Placed {
  const g = new graphlib.Graph()
  g.setGraph({ rankdir: 'BT', ranker: 'longest-path', nodesep: 24, ranksep: 56 })
  g.setDefaultEdgeLabel(() => ({}))
  for (const id of shape.ids) g.setNode(id, { width: W, height: H })
  const edges = visibleEdges(shape)
  for (const [before, after] of edges) g.setEdge(after, before)
  place(g)
  const positions = shape.ids.map((id): [string, number, number] => {
    const n = g.node(id)
    return [id, Math.round(n.x - W / 2), Math.round(n.y - H / 2)]
  })
  return { edges, positions }
}
