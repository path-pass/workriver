// An output's reads (page.md 21.2 rule 4, 5.3): the last rows first, older above, catching up
// page by page, and a failure that ends its list.
import { describe, expect, it } from 'vitest'
import { Refused, SessionMoved, Unreachable } from '../../api/client'
import type { OutputWay } from '../../api/calls'
import { ALWAYS } from '../../api/live'
import type { OutputItem, OutputPage } from '../../api/wire'
import type { Held } from './held'
import { OutputReads } from './reads'

const row = (seq: number): OutputItem => ({ file: 'a', seq, generation: 1, turn: 1, kind: 'notice', at: '2026-12-10T00:00:00Z', body: { text: `n${seq}`, level: 'info' } })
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
    async answer(p: OutputPage | Error, index = 0) {
      const w = waiting.splice(index, 1)[0]!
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
  it.each(['older', 'forward'])('fills only the loaded range when the %s reply arrives first', async first => {
    const s = service()
    const { r, seen, seqs, last } = reads(s)
    const at = (generation: number, seq: number) => ({ ...row(seq), generation })
    const opened = r.read(ALWAYS)
    await s.answer(page([], { items: [at(3, 8)], older: 'o8', upto: 'u8' }))
    await opened
    const up = r.older('a/3/8')
    const forward = r.read(ALWAYS)
    // The older snapshot predates 2:7. The forward reply overlaps 2:6,
    // fills 2:7 and includes 1:4 above a still unread page.
    const older = page([], { items: [at(2, 6)], older: 'o6' })
    const late = page([], { items: [at(1, 4), at(2, 6), at(2, 7)], upto: 'caught' })
    if (first === 'forward') {
      await s.answer(late, 1)
      await s.answer(older)
    } else {
      await s.answer(older)
      await s.answer(late)
    }
    await Promise.all([up, forward])
    expect(seen.some(x => x.held?.items.some(item => item.seq === 4))).toBe(false)
    expect(seqs()).toEqual([6, 7, 8])
    expect(last().held?.upto).toBe('caught')
    const rest = r.older('a/2/6')
    await s.answer(page([], { items: [at(1, 4), at(1, 5)] }))
    await rest
    expect(seqs()).toEqual([4, 5, 6, 7, 8])
    expect(s.asked).toEqual([{}, { before: 'o8' }, { after: 'u8' }, { before: 'o6' }])
  })

  it('uses a waiting reply and keeps reading both ways after an unexpected older read error', async () => {
    const s = service()
    const { r, seqs } = reads(s)
    const opened = r.read(ALWAYS)
    await s.answer(page([8], { older: 'o8' }))
    await opened

    const moved = new SessionMoved('/output')
    const replies = Promise.allSettled([r.older('a/1/8'), r.read(ALWAYS)])
    await s.answer(page([9]), 1)
    expect(seqs()).toEqual([8])
    await s.answer(moved)
    expect(await replies).toEqual([{ status: 'rejected', reason: moved }, { status: 'fulfilled', value: undefined }])
    expect(seqs()).toEqual([8, 9])

    const following = r.read(ALWAYS)
    await s.answer(page([10]))
    await following
    const older = r.older('a/1/8')
    expect(s.asked.slice(-2)).toEqual([{ after: 'u9' }, { before: 'o8' }])
    await s.answer(page([7]))
    await older
    expect(seqs()).toEqual([7, 8, 9, 10])
  })

  it('keeps the stop at the end through older pages, replacing it on a forward read', async () => {
    const s = service()
    const { r, last } = reads(s)
    void r.read(ALWAYS)
    await s.answer(page([8], { older: 'o8', stopped: 'source' }))
    expect(last().held?.stopped).toBe('source')
    void r.older('a/1/8')
    await s.answer(page([7], { older: 'o7' }))
    expect(last().held?.stopped).toBe('source')
    void r.read(ALWAYS)
    await s.answer(page([], { upto: 'u8', stopped: 'bad page' }))
    expect(last().held?.stopped).toBe('bad page')
    void r.older('a/1/7')
    await s.answer(page([1]))
    expect(last().held?.stopped).toBe('bad page')
    void r.read(ALWAYS)
    await s.answer(page([9]))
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
    void r.older('a/1/7')
    expect(s.asked).toHaveLength(1)
    void r.older('a/1/8')
    void r.older('a/1/8')
    expect(s.asked).toEqual([{}, { before: 'o8' }])
    await s.answer(page([6, 7], { older: 'o6' }))
    expect(seqs()).toEqual([6, 7, 8, 9])
    expect(last().held?.older).toBe('o6')
    void r.older('a/1/6')
    await s.answer(page([5]))
    expect(last().held?.older).toBeUndefined()
    void r.older('a/1/5')
    expect(s.asked).toHaveLength(3)
  })

  it('keeps a late older page with a new file and follows across reused numbers', async () => {
    const s = service()
    const { r, seqs, last } = reads(s)
    void r.read(ALWAYS)
    await s.answer(page([8, 9], { older: 'o8' }))
    const made = last().held!.made
    void r.older('b/2/8')
    expect(s.waiting).toBe(0)
    void r.older('a/1/8')
    void r.read(ALWAYS)
    await s.answer(page([7]))
    const next = (seq: number) => ({ ...row(seq), file: 'b', generation: 2 })
    await s.answer(page([], { items: [next(1)], newer: 'n1' }))
    expect(s.asked.at(-1)).toEqual({ after: 'n1' })
    await s.answer(page([], { items: [next(2)] }))
    expect(seqs()).toEqual([7, 8, 9, 1, 2])
    expect(last().held!.made).toBe(made)
  })

  it('discards a stale answer and failure after an invalid position replaces the list', async () => {
    for (const late of [page([10], { newer: 'n10' }), refused('agents.not_found')]) {
      const s = service()
      const { r, seen, seqs } = reads(s)
      void r.read(ALWAYS)
      await s.answer(page([8, 9], { older: 'o8' }))
      void r.older('a/1/8')
      void r.read(ALWAYS)
      expect(s.asked).toEqual([{}, { before: 'o8' }, { after: 'u9' }])
      await s.answer(refused('position.invalid'))
      const shown = seen.length
      await s.answer(late)
      expect(seen).toHaveLength(shown)
      await s.answer(page([1]))
      expect(seqs()).toEqual([1])
      expect(s.waiting).toBe(0)
    }
  })

  it('a position no longer taken reads the last rows again; another refusal is shown; unreachable keeps what is shown', async () => {
    const s = service()
    const { r, seen, seqs } = reads(s)
    void r.read(ALWAYS)
    await s.answer(page([8, 9]))
    // It tells its reader, which reads again (live.ts).
    const cut = expect(r.read(ALWAYS)).rejects.toBeInstanceOf(Unreachable)
    await s.answer(new Unreachable())
    await cut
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

  it('a list read anew without an answer keeps the one shown, until the next read shows the new one', async () => {
    const s = service()
    let owed: Promise<void> = Promise.resolve()
    const seen: { held?: Held; error?: unknown }[] = []
    const r: OutputReads = new OutputReads({ read: s.read, again: () => void (owed = r.read(ALWAYS)) }, (held, error) => seen.push({ held, error }))
    const seqs = () => seen.at(-1)!.held?.items.map(x => x.seq)
    void r.read(ALWAYS)
    await s.answer(page([8, 9], { older: 'o8' }))
    void r.older('a/1/8')
    void r.read(ALWAYS)
    await s.answer(refused('position.invalid'), 1)
    const cut = expect(owed).rejects.toBeInstanceOf(Unreachable)
    await s.answer(new Unreachable(), 1)
    await cut
    expect(seqs()).toEqual([8, 9])
    // The old list's page up is not used, though that list still stands.
    await s.answer(page([7]))
    expect(seqs()).toEqual([8, 9])
    void r.read(ALWAYS)
    expect(s.asked.at(-1)).toEqual({})
    await s.answer(page([20]))
    expect(seqs()).toEqual([20])
    expect(seen.every(x => x.error === undefined)).toBe(true)
  })

  it('a page up without an answer is the scroll\'s to ask again, not owed', async () => {
    const s = service()
    const { r, seqs } = reads(s)
    void r.read(ALWAYS)
    await s.answer(page([8, 9], { older: 'o8' }))
    for (let k = 1; k <= 2; k++) {
      const one = r.older('a/1/8')
      expect(s.asked).toHaveLength(1 + k)
      await s.answer(new Unreachable())
      await one
    }
    expect(seqs()).toEqual([8, 9])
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
