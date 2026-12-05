// The flow's layout as the page holds it (page.md 5.1, 21.4's P3): laid out in a worker, off the
// page's thread, and only when the graph's shape changes. A task's change that leaves the shape
// as it was (its state, its title, its agent) redraws its node and lays nothing out again; a new
// task or dependency is laid out in the worker while the old picture stays, and the new one
// replaces it once it comes.
import { createContext, useContext, useEffect, useRef, useState } from 'react'
import { shapeKey, type Positions, type Shape } from './graph'
import type { Placed } from './layout'

/** What lays a shape out: the worker on the page, a fake in a test. */
export interface Layouter {
  lay(shape: Shape): Promise<Placed>
}

/** One worker for the page, made when the first flow is drawn; its requests are numbered. */
class WorkerLayouter implements Layouter {
  private worker: Worker | null = null
  private n = 0
  private waiting = new Map<number, { ok: (p: Placed) => void; fail: (e: unknown) => void }>()

  lay(shape: Shape): Promise<Placed> {
    if (!this.worker) {
      const w = new Worker(new URL('./layout.worker.ts', import.meta.url), { type: 'module' })
      w.onmessage = (e: MessageEvent<{ n: number; placed: Placed }>) => {
        this.waiting.get(e.data.n)?.ok(e.data.placed)
        this.waiting.delete(e.data.n)
      }
      // A worker that fails fails what waits on it; the next request makes another.
      w.onerror = e => {
        for (const p of this.waiting.values()) p.fail(e)
        this.waiting.clear()
        this.worker?.terminate()
        this.worker = null
      }
      this.worker = w
    }
    const n = ++this.n
    return new Promise((ok, fail) => {
      this.waiting.set(n, { ok, fail })
      this.worker!.postMessage({ n, shape })
    })
  }
}

let page: Layouter | null = null
/** The page's layouter, made on first use. */
export const LayouterContext = createContext<() => Layouter>(() => (page ??= new WorkerLayouter()))

/** The positions laid out for a shape, and whether they are the present shape's. */
export interface Laid {
  key: string
  pos: Positions
  /** When it came (`performance.now()`), for the page's marks. */
  at: number
}

/**
 * The layout of `shape`: the last one that came, which is the present shape's or, while the
 * worker lays a new shape out, the one before; null before the first. Only the latest request's
 * answer is taken. A failed layout is `error`, and the picture before it stays.
 */
export function useLaidOut(shape: Shape): { laid: Laid | null; error: unknown; retry: () => void } {
  const layouter = useContext(LayouterContext)
  const key = shapeKey(shape)
  const [laid, setLaid] = useState<Laid | null>(null)
  const [error, setError] = useState<unknown>(undefined)
  const [tries, setTries] = useState(0)
  const asked = useRef<string | null>(null)
  const latest = useRef(shape)
  latest.current = shape
  const using = useRef(layouter)
  using.current = layouter
  useEffect(() => {
    if (asked.current === key) return
    asked.current = key
    let live = true
    using
      .current()
      .lay(latest.current)
      .then(
        placed => {
          if (!live) return
          setLaid({ key, pos: new Map(placed.map(([id, x, y]) => [id, { x, y }])), at: performance.now() })
          setError(undefined)
        },
        e => {
          if (!live) return
          asked.current = null
          setError(e)
        },
      )
    return () => {
      live = false
      if (asked.current === key) asked.current = null
    }
  }, [key, tries])
  return { laid, error, retry: () => setTries(n => n + 1) }
}
