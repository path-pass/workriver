// The flow's layout as the page holds it (page.md 5.1, 21.4's P3): laid out in a worker, off the
// page's thread, and only when the graph's shape changes.
//
// The picture is one value (the shape it was laid out for and its positions) that a finished
// layout replaces whole; until then the picture before is drawn entire, its edges included, and
// only a task's state is drawn from the live read. The layout's own state (waiting, failed) is a
// second value, shown beside whatever picture there is.
//
// A layout request belongs to the view that asked: when the view leaves or asks again, its
// request leaves the worker's queue, and a worker whose running layout has no asker left is ended
// (what still waits goes to a new one). A layout that has not answered within LAYOUT_BOUND_MS is
// the failed state, by the same path: its request is taken back, and a retry asks again.
import { createContext, useContext, useEffect, useRef, useState } from 'react'
import { shapeKey, type Positions, type Shape } from './graph'
import type { Placed } from './layout'

/**
 * The longest a layout may take before it counts as failed. Measured on `year`'s large intent
 * (1,500 tasks): the worker alone p95 245.6 ms (Chromium) / 118 ms (WebKit, P0); the data to the
 * picture p95 154 / 114 ms (P3). Forty times the slowest, for a slower machine.
 */
export const LAYOUT_BOUND_MS = 10_000

/** A layout that did not answer within LAYOUT_BOUND_MS. */
export class LayoutTimedOut extends Error {
  constructor() {
    super(`no layout within ${LAYOUT_BOUND_MS} ms`)
  }
}

/** What lays a shape out: the worker on the page, a fake in a test. `signal` takes the request back. */
export interface Layouter {
  lay(shape: Shape, signal: AbortSignal): Promise<Placed>
}

interface Job {
  n: number
  shape: Shape
  ok: (p: Placed) => void
  fail: (e: unknown) => void
  /** Its asker took it back. */
  gone: boolean
}

/** The page's layouts, in one worker at a time; its requests are numbered. */
export class WorkerLayouter implements Layouter {
  private worker: Worker | null = null
  /** What the present worker was given, in order: it lays out the first. */
  private posted: Job[] = []
  private n = 0

  constructor(private readonly make: () => Worker = () => new Worker(new URL('./layout.worker.ts', import.meta.url), { type: 'module' })) {}

  /** The requests still asked for. */
  get waiting(): number {
    return this.posted.filter(j => !j.gone).length
  }

  lay(shape: Shape, signal: AbortSignal): Promise<Placed> {
    return new Promise((ok, fail) => {
      if (signal.aborted) return fail(signal.reason)
      const job: Job = { n: ++this.n, shape, ok, fail, gone: false }
      signal.addEventListener('abort', () => this.leave(job, signal.reason), { once: true })
      this.post(job)
    })
  }

  private post(job: Job) {
    if (!this.worker) {
      const w = this.make()
      w.onmessage = (e: MessageEvent<{ n: number; placed: Placed }>) => this.answered(w, e.data.n, e.data.placed)
      // A worker that fails fails what waits on it; the next request makes another.
      w.onerror = e => this.broke(w, e)
      this.worker = w
    }
    this.posted.push(job)
    this.worker.postMessage({ n: job.n, shape: job.shape })
  }

  private answered(w: Worker, n: number, placed: Placed) {
    if (w !== this.worker) return
    const i = this.posted.findIndex(j => j.n === n)
    if (i < 0) return
    const [job] = this.posted.splice(i, 1)
    if (!job!.gone) job!.ok(placed)
    this.endIfUnasked()
  }

  private leave(job: Job, reason: unknown) {
    if (job.gone) return
    job.gone = true
    job.fail(reason)
    this.endIfUnasked()
  }

  /** A worker whose running layout has no asker left is ended; what still waits goes to a new one. */
  private endIfUnasked() {
    if (!this.posted[0]?.gone) return
    this.worker?.terminate()
    this.worker = null
    const still = this.posted.filter(j => !j.gone)
    this.posted = []
    for (const j of still) this.post(j)
  }

  private broke(w: Worker, e: unknown) {
    if (w !== this.worker) return
    w.terminate()
    this.worker = null
    const all = this.posted
    this.posted = []
    for (const j of all) if (!j.gone) j.fail(e)
  }
}

let page: Layouter | null = null
/** The page's layouter, made on first use. */
export const LayouterContext = createContext<() => Layouter>(() => (page ??= new WorkerLayouter()))

/** The graph as last laid out: the shape it was laid out for and its positions. */
export interface Picture {
  key: string
  shape: Shape
  pos: Positions
  /** When it came (`performance.now()`), for the page's marks. */
  at: number
}

/** The layout's own state: the present shape laid out, being laid out, or failed. */
export type LayoutState = { kind: 'done' } | { kind: 'waiting' } | { kind: 'failed'; error: unknown }

/**
 * One request for a layout: a new object each time one is asked (a new shape, a retry), so that
 * its state, waiting or failed, is its own and never an earlier request's for the same shape.
 */
interface Request {
  key: string
  shape: Shape
}

/**
 * The picture of `shape`: the last one laid out (the present shape's, or the one before while the
 * worker lays the present one out), null before the first; and the layout's state beside it.
 */
export function useLaidOut(shape: Shape): { picture: Picture | null; state: LayoutState; retry: () => void } {
  const layouter = useContext(LayouterContext)
  const key = shapeKey(shape)
  const [picture, setPicture] = useState<Picture | null>(null)
  const [request, setRequest] = useState<Request>(() => ({ key, shape }))
  // A new shape is a new request, made while drawing so that no draw shows the old one's state.
  if (request.key !== key) setRequest({ key, shape })
  const [failure, setFailure] = useState<{ request: Request; error: unknown } | null>(null)
  const using = useRef(layouter)
  using.current = layouter
  const have = useRef<string | null>(null)
  useEffect(() => {
    if (have.current === request.key) return
    const asking = new AbortController()
    let left = false
    const bound = setTimeout(() => asking.abort(new LayoutTimedOut()), LAYOUT_BOUND_MS)
    using
      .current()
      .lay(request.shape, asking.signal)
      .then(
        placed => {
          if (left) return
          have.current = request.key
          setPicture({ key: request.key, shape: { ids: request.shape.ids, edges: placed.edges }, pos: new Map(placed.positions.map(([id, x, y]) => [id, { x, y }])), at: performance.now() })
        },
        error => {
          if (!left) setFailure({ request, error })
        },
      )
      .finally(() => clearTimeout(bound))
    return () => {
      left = true
      clearTimeout(bound)
      asking.abort(new DOMException('the view left or asked again', 'AbortError'))
    }
  }, [request])
  const state: LayoutState = picture?.key === key ? { kind: 'done' } : failure?.request === request ? { kind: 'failed', error: failure.error } : { kind: 'waiting' }
  return { picture, state, retry: () => setRequest({ key, shape }) }
}
