import { describe, expect, it } from 'vitest'
import { WorkerRows } from './maker'
import type { Row } from './rows'

/** A worker that keeps what it was sent and answers when the test says. */
class FakeWorker {
  sent: { n: number }[] = []
  ended = false
  onmessage: ((e: { data: unknown }) => void) | null = null
  onerror: ((e: unknown) => void) | null = null
  postMessage(m: { n: number }) {
    this.sent.push(m)
  }
  terminate() {
    this.ended = true
  }
  answer(n: number, rows: Row[]) {
    this.onmessage?.({ data: { n, rows } })
  }
}

const ROWS: Row[] = [{ kind: 'file', file: 0 }]

describe('the code view’s rows maker', () => {
  it('answers a request with its rows, in one worker', async () => {
    const made: FakeWorker[] = []
    const m = new WorkerRows(() => (made.push(new FakeWorker()), made.at(-1) as unknown as Worker))
    const a = m.rows([], 0)
    made[0]!.answer(made[0]!.sent[0]!.n, ROWS)
    expect(await a).toEqual(ROWS)
    const b = m.rows([], 1)
    made[0]!.answer(made[0]!.sent[1]!.n, ROWS)
    expect(await b).toEqual(ROWS)
    expect(made).toHaveLength(1)
  })

  it('asked again before it answered, it ends that worker, never answers the first, and a new worker answers the second', async () => {
    const made: FakeWorker[] = []
    const m = new WorkerRows(() => (made.push(new FakeWorker()), made.at(-1) as unknown as Worker))
    let first: Row[] | 'none' = 'none'
    void m.rows([], 0).then(r => (first = r))
    const second = m.rows([], 0)
    expect(made[0]!.ended).toBe(true)
    made[0]!.answer(made[0]!.sent[0]!.n, ROWS)
    made[1]!.answer(made[1]!.sent[0]!.n, ROWS)
    expect(await second).toEqual(ROWS)
    expect(first).toBe('none')
  })

  it('a worker that breaks fails what waits on it; the next request makes another', async () => {
    const made: FakeWorker[] = []
    const m = new WorkerRows(() => (made.push(new FakeWorker()), made.at(-1) as unknown as Worker))
    const a = m.rows([], 0)
    made[0]!.onerror?.(new Error('broke'))
    await expect(a).rejects.toThrow('broke')
    expect(made[0]!.ended).toBe(true)
    void m.rows([], 0)
    expect(made).toHaveLength(2)
  })
})
