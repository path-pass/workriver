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
export type Placed = [string, number, number][]

export function lay(shape: Shape): Placed {
  const g = new graphlib.Graph()
  g.setGraph({ rankdir: 'BT', ranker: 'longest-path', nodesep: 24, ranksep: 56 })
  g.setDefaultEdgeLabel(() => ({}))
  for (const id of shape.ids) g.setNode(id, { width: W, height: H })
  for (const [before, after] of shape.edges) g.setEdge(after, before)
  place(g)
  return shape.ids.map(id => {
    const n = g.node(id)
    return [id, Math.round(n.x - W / 2), Math.round(n.y - H / 2)]
  })
}
