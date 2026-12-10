// A reading (reading.ts), fed the route's own answer (__fixtures__/route.json, as
// crates/workriver/tests/entry.rs writes it): what it keeps of the pages it read.
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { expect, it, vi } from 'vitest'
import type { LineDiff } from '../api/types'
import { FIRST, SECOND } from './__fixtures__/diff'
import { useReading, type ReadingState } from './reading'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

// The route's answers, at once; or, while a test holds `asked`, each call kept with its deferred answer.
const route = vi.hoisted(() => ({ asked: null as null | { way: { commit?: string; after?: string }; answer: (d: LineDiff) => void }[] }))
vi.mock('../api/calls', () => ({
  lineDiff: (_: string, way: { commit?: string; after?: string } = {}): Promise<LineDiff> =>
    route.asked ? new Promise(answer => route.asked!.push({ way, answer })) : Promise.resolve(way.after ? SECOND : FIRST),
}))

it("a page's patch texts are let go once read into rows: the reading keeps each file's name, state and counts", async () => {
  let got: (ReadingState & { more: () => void }) | undefined
  const Probe = () => ((got = useReading('l1', undefined, 0)), null)
  const host = document.createElement('div')
  const root = createRoot(host)
  await act(async () => root.render(<Probe />))
  await vi.waitFor(() => expect(got!.reading).toBeDefined())
  await act(async () => got!.more())
  await vi.waitFor(() => expect(got!.reading!.next).toBeUndefined())
  const r = got!.reading!
  expect(r.files.map(f => f.path)).toEqual([...FIRST.files.items, ...SECOND.files.items].map(f => f.path))
  expect(r.views.some(v => v.hunks.length > 0)).toBe(true)
  // Nothing it keeps holds a patch: not its files, not the first page it keeps.
  expect(JSON.stringify({ first: r.first, files: r.files })).not.toContain('diff --git')
  act(() => root.unmount())
})

it('a next page of an earlier reading of the same line is dropped: A, then B, then A again (the review’s order)', async () => {
  route.asked = []
  let got: (ReadingState & { more: () => void }) | undefined
  const Probe = ({ commit }: { commit?: string }) => ((got = useReading('l1', commit, 0)), null)
  const host = document.createElement('div')
  const root = createRoot(host)
  const settle = () => act(() => new Promise(r => setTimeout(r, 0)))
  // A: its first page, then its next page asked and not answered yet.
  await act(async () => root.render(<Probe />))
  await act(async () => route.asked![0]!.answer(FIRST))
  await settle()
  await act(async () => got!.more())
  const oldNext = route.asked![1]!
  expect(oldNext.way.after).toBe(FIRST.files.next)
  // B, read; then A again, its first page not come yet.
  await act(async () => root.render(<Probe commit={'2'.repeat(40)} />))
  await act(async () => route.asked![2]!.answer({ ...FIRST, files: { items: FIRST.files.items.slice(0, 1) } }))
  await settle()
  await act(async () => root.render(<Probe />))
  // The first A's next page comes now: it is not this reading's.
  await act(async () => oldNext.answer(SECOND))
  await settle()
  expect(got!.reading).toBeUndefined()
  expect(got!.paging).toBe(false)
  // The new A's first page: its own files alone; and it can read on (no page of another holds it).
  await act(async () => route.asked![3]!.answer(FIRST))
  await settle()
  expect(got!.reading!.files.map(f => f.path)).toEqual(FIRST.files.items.map(f => f.path))
  await act(async () => got!.more())
  expect(route.asked).toHaveLength(5)
  expect(route.asked![4]!.way.after).toBe(FIRST.files.next)
  act(() => root.unmount())
  route.asked = null
})
