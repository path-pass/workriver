// An output's reads (page.md 21.2 rule 4, 5.3): the last rows first, older above, catching up
// page by page, `file_changed` replacing the list, and a failure that ends its list.
import { describe, expect, it } from 'vitest'
import { Refused, Unreachable } from '../../api/client'
import type { OutputWay } from '../../api/calls'
import { ALWAYS } from '../../api/live'
import type { OutputItem, OutputPage } from '../../api/wire'
import type { Held } from './held'
import { OutputReads } from './reads'

const row = (seq: number): OutputItem => ({ seq, generation: 1, turn: 1, kind: 'notice', at: '2026-12-10T00:00:00Z', body: { text: `n${seq}`, level: 'info' } })
const page = (seqs: number[], p: Partial<OutputPage> = {}): OutputPage => ({ items: seqs.map(row), upto: `u${seqs.at(-1) ?? 0}`, ...p })
const refused = (code: string) => new Refused(422, { kind: 'invalid', code, params: {}, message: code })

/** A service the test answers by hand, request by request. */
function service() {
  const asked: OutputWay[] = []
  const waiting: { resolve: (p: OutputPage) => void; reject: (e: unknown) => void }[] = []
  return {
    asked,
    read: (way: OutputWay) => {
      asked.push(way)
      return new Promise<OutputPage>((resolve, reject) => waiting.push({ resolve, reject }))
    },
    async answer(p: OutputPage | Error) {
      const w = waiting.shift()!
      if (p instanceof Error) w.reject(p)
      else w.resolve(p)
      await new Promise(r => setTimeout(r, 0))
    },
    get waiting() {
      return waiting.length
    },
  }
}

function reads(s: ReturnType<typeof service>) {
  const seen: { held?: Held; error?: unknown }[] = []
  const r: OutputReads = new OutputReads({ read: s.read, again: () => void r.read(ALWAYS) }, (held, error) => seen.push({ held, error }))
  const last = () => seen.at(-1)!
  const seqs = () => last().held?.items.map(x => x.seq)
  return { r, seen, last, seqs }
}

describe("an output's reads", () => {
  it('keeps the stop at the end through older pages, replacing it on a new file or a forward read', async () => {
    const s = service()
    const { r, last } = reads(s)
    void r.read(ALWAYS)
    await s.answer(page([8], { older: 'o8', stopped: 'source' }))
    expect(last().held?.stopped).toBe('source')
    void r.older(8)
    await s.answer(page([7], { older: 'o7' }))
    expect(last().held?.stopped).toBe('source')
    void r.read(ALWAYS)
    await s.answer(page([], { upto: 'u8', stopped: 'bad page' }))
    expect(last().held?.stopped).toBe('bad page')
    void r.older(7)
    await s.answer(page([1], { file_changed: true }))
    expect(last().held?.stopped).toBeUndefined()
  })

  it('opens at the last rows, then catches up page by page from the position given, until a page has no newer', async () => {
    const s = service()
    const { r, seqs } = reads(s)
    void r.read(ALWAYS)
    expect(s.asked).toEqual([{}])
    await s.answer(page([8, 9], { older: 'o8' }))
    expect(seqs()).toEqual([8, 9])
    void r.read(ALWAYS)
    expect(s.asked.at(-1)).toEqual({ after: 'u9' })
    await s.answer(page([10, 11], { newer: 'n11' }))
    expect(s.asked.at(-1)).toEqual({ after: 'n11' })
    await s.answer(page([12]))
    expect(seqs()).toEqual([8, 9, 10, 11, 12])
    expect(s.waiting).toBe(0)
  })

  it('reads older above the list from `older`, once at a time, and only for the list drawn', async () => {
    const s = service()
    const { r, seqs, last } = reads(s)
    void r.read(ALWAYS)
    await s.answer(page([8, 9], { older: 'o8' }))
    void r.older(7)
    expect(s.asked).toHaveLength(1)
    void r.older(8)
    void r.older(8)
    expect(s.asked).toEqual([{}, { before: 'o8' }])
    await s.answer(page([6, 7], { older: 'o6' }))
    expect(seqs()).toEqual([6, 7, 8, 9])
    expect(last().held?.older).toBe('o6')
    void r.older(6)
    await s.answer(page([5]))
    expect(last().held?.older).toBeUndefined()
    void r.older(5)
    expect(s.asked).toHaveLength(3)
  })

  it('a page of another file replaces the list, which is another list', async () => {
    const s = service()
    const { r, seqs, last } = reads(s)
    void r.read(ALWAYS)
    await s.answer(page([8, 9]))
    const made = last().held!.made
    void r.read(ALWAYS)
    await s.answer(page([1, 2], { file_changed: true }))
    expect(seqs()).toEqual([1, 2])
    expect(last().held!.made).not.toBe(made)
  })

  it("a page of another file is a new list: what was asked of the list before is dropped, a page or a failure", async () => {
    for (const late of [page([10], { newer: 'n10' }), refused('agents.not_found')]) {
      const s = service()
      const { r, seen, seqs } = reads(s)
      void r.read(ALWAYS)
      await s.answer(page([8, 9], { older: 'o8' }))
      void r.older(8)
      void r.read(ALWAYS)
      expect(s.asked).toEqual([{}, { before: 'o8' }, { after: 'u9' }])
      await s.answer(page([1], { file_changed: true }))
      expect(seqs()).toEqual([1])
      const shown = seen.length
      await s.answer(late)
      expect(seen).toHaveLength(shown)
      expect(s.waiting).toBe(0)
      void r.read(ALWAYS)
      expect(s.asked.at(-1)).toEqual({ after: 'u1' })
    }
  })

  it('a forward page of another file goes on from the new list until a page has no newer', async () => {
    const s = service()
    const { r, seqs } = reads(s)
    void r.read(ALWAYS)
    await s.answer(page([8, 9]))
    void r.read(ALWAYS)
    await s.answer(page([1], { file_changed: true, newer: 'n1' }))
    expect(s.asked.at(-1)).toEqual({ after: 'n1' })
    await s.answer(page([2]))
    expect(seqs()).toEqual([1, 2])
  })

  it('a position no longer taken reads the last rows again; another refusal is shown; unreachable keeps what is shown', async () => {
    const s = service()
    const { r, seen, seqs } = reads(s)
    void r.read(ALWAYS)
    await s.answer(page([8, 9]))
    void r.read(ALWAYS)
    await s.answer(new Unreachable())
    expect(seqs()).toEqual([8, 9])
    void r.read(ALWAYS)
    await s.answer(refused('position.invalid'))
    expect(s.asked.at(-1)).toEqual({})
    await s.answer(page([20]))
    expect(seqs()).toEqual([20])
    void r.read(ALWAYS)
    await s.answer(refused('agents.not_found'))
    expect(seen.at(-1)).toEqual({ held: undefined, error: refused('agents.not_found') })
  })

  it('a closed view uses no answer and reads nothing more', async () => {
    const s = service()
    const { r, seen } = reads(s)
    void r.read(ALWAYS)
    r.close()
    await s.answer(page([1]))
    void r.read(ALWAYS)
    expect(seen).toEqual([])
    expect(s.asked).toHaveLength(1)
  })
})
