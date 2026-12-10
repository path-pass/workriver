// What is shown beyond the hunks (expand.ts), on two readings of the route's own first page
// (__fixtures__/route.json): a whole read belongs to the reading that asked it.
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { expect, it, vi } from 'vitest'
import { diffWordsWithSpace } from 'diff'
import { FIRST } from './__fixtures__/diff'
import { useExpand, type Expand } from './expand'
import type { Reading } from './reading'
import { viewOf } from './rows'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

// Each whole read kept with its deferred answer.
const wholes = vi.hoisted(() => [] as { path: string; reading: string; reject: (e: unknown) => void }[])
vi.mock('../api/calls', () => ({
  lineWhole: (_: string, way: { reading: string; path: string }) => new Promise((_resolve, reject) => wholes.push({ ...way, reject })),
}))

/** A reading of the route's first page, a first page of its own (each reading's is another object). */
const readingOf = (reading: string): Reading => {
  const { files, ...head } = FIRST
  return { first: { ...head, reading }, files: files.items, views: files.items.map(viewOf), at: 0, words: diffWordsWithSpace }
}

it('a whole read of another reading that fails does not free the same file of this one: no second read of it (the review’s order)', async () => {
  let got: Expand | undefined
  const Probe = ({ r }: { r: Reading }) => ((got = useExpand('l1', undefined, r)), null)
  const root = createRoot(document.createElement('div'))
  const [a, b] = [readingOf('A'), readingOf('B')]
  // In A, file 0 asked whole; then B, file 0 asked whole there.
  await act(async () => root.render(<Probe r={a} />))
  act(() => got!.whole(0, true))
  await act(async () => root.render(<Probe r={b} />))
  act(() => got!.whole(0, true))
  expect(wholes.map(w => w.reading)).toEqual(['A', 'B'])
  // A's read fails: B's file 0 is still being read, so asking again reads nothing.
  await act(async () => wholes[0]!.reject(new Error('A failed')))
  act(() => got!.whole(0, true))
  expect(wholes.map(w => w.reading)).toEqual(['A', 'B'])
  expect(got!.wholes[0]).toEqual({ state: 'reading' })
  act(() => root.unmount())
})
