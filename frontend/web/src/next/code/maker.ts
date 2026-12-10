// What works a page's files into rows for the code view: a worker of the view's own on the
// page, the same function on the test's thread in a test.
//
// A worker belongs to one code view. Asking again before the last answer came ends the worker
// and starts another, so a file still being compared for a reading no longer shown stops at once.
import { createContext } from 'react'
import type { FileChange } from '../api/types'
import type { Row } from './rows'

export interface RowsMaker {
  /** The rows of `files`, the first of them the `first`th of their reading. */
  rows(files: FileChange[], first: number): Promise<Row[]>
  /** The view is gone: nothing more is asked. */
  end(): void
}

/** The page's: one worker, its requests numbered; a request asked while another runs ends the other. */
export class WorkerRows implements RowsMaker {
  private worker: Worker | null = null
  private n = 0
  private waiting: { n: number; ok: (r: Row[]) => void; fail: (e: unknown) => void } | null = null

  constructor(private readonly make: () => Worker = () => new Worker(new URL('./rows.worker.ts', import.meta.url), { type: 'module' })) {}

  rows(files: FileChange[], first: number): Promise<Row[]> {
    if (this.waiting) this.end()
    const w = (this.worker ??= this.started())
    return new Promise((ok, fail) => {
      this.waiting = { n: ++this.n, ok, fail }
      w.postMessage({ n: this.n, files, first })
    })
  }

  end() {
    this.worker?.terminate()
    this.worker = null
    // Its asker went on to another reading or left: what it waited for is not wanted.
    this.waiting = null
  }

  private started(): Worker {
    const w = this.make()
    w.onmessage = (e: MessageEvent<{ n: number; rows: Row[] }>) => {
      if (w !== this.worker || this.waiting?.n !== e.data.n) return
      const { ok } = this.waiting
      this.waiting = null
      ok(e.data.rows)
    }
    w.onerror = e => {
      if (w !== this.worker) return
      const waiting = this.waiting
      this.end()
      waiting?.fail(e)
    }
    return w
  }
}

/** Makes the code view's rows maker; a test gives one that works on its own thread. */
export const RowsMakerContext = createContext<() => RowsMaker>(() => new WorkerRows())
