// The layout's worker (page.md 5.1, perf.md item 16): a shape in, its visible edges and positions out, tagged with
// the request's number, which the page matches to its request.
import { lay } from './layout'
import type { Shape } from './graph'

const scope = self as unknown as { onmessage: ((e: MessageEvent<{ n: number; shape: Shape }>) => void) | null; postMessage(m: unknown): void }

scope.onmessage = e => {
  const { n, shape } = e.data
  scope.postMessage({ n, placed: lay(shape) })
}
