// A reading (reading.ts), fed the route's own answer (__fixtures__/route.json, as
// crates/workriver/tests/entry.rs writes it): what it keeps of the pages it read.
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { expect, it, vi } from 'vitest'
import type { LineDiff } from '../api/types'
import { FIRST, SECOND } from './__fixtures__/diff'
import { useReading, type ReadingState } from './reading'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

vi.mock('../api/calls', () => ({
  lineDiff: (_: string, way: { after?: string } = {}): Promise<LineDiff> => Promise.resolve(way.after ? SECOND : FIRST),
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
