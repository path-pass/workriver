// The patch of react-virtuoso (patches/README.md), kept for the agent's output (Output.tsx),
// which puts older pages above by a lower `firstItemIndex`: rows put above take their heights
// from `heightEstimates` (given before), and the list moves by their sum. What the patch leaves as it was is checked in real browsers against
// the unpatched build (e2e/virtuoso.spec.ts). Without the patch (a fresh install that skipped it, an upgrade) each such row is
// given the last measured row's height, and this fails.
import { readFileSync } from 'node:fs'
import { act, createRef } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { Virtuoso, VirtuosoMockContext, type StateSnapshot, type VirtuosoHandle } from 'react-virtuoso'
import { afterEach, beforeEach, expect, it } from 'vitest'

let root: Root, host: HTMLDivElement
beforeEach(() => {
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

const rows = (from: number, n: number) => Array.from({ length: n }, (_, k) => `m${from + k}`)

function list(ref: React.Ref<VirtuosoHandle>, data: string[], first: number, above?: number[]) {
  return (
    <VirtuosoMockContext.Provider value={{ viewportHeight: 300, itemHeight: 50 }}>
      <Virtuoso ref={ref} style={{ height: 300 }} data={data} firstItemIndex={first} heightEstimates={above} computeItemKey={(_, m) => m} itemContent={(_, m) => <div>{m}</div>} />
    </VirtuosoMockContext.Provider>
  )
}

it('is the version the patch is for, pinned exactly', () => {
  const version = (f: string) => JSON.parse(readFileSync(f, 'utf8')) as { version?: string; dependencies: Record<string, string> }
  expect(version('package.json').dependencies['react-virtuoso']).toBe('4.18.24')
  expect(version('node_modules/react-virtuoso/package.json').version).toBe('4.18.24')
})

it('puts rows above at the heights given, and moves the list by their sum', async () => {
  const ref = createRef<VirtuosoHandle>()
  const old = rows(10, 10)
  act(() => root.render(list(ref, old, 1000)))
  // The heights are given first, while the first index is the old one (the list's own size
  // props keep their order), then the rows are put above.
  act(() => root.render(list(ref, old, 1000, [10, 20, 30])))
  act(() => root.render(list(ref, [...rows(7, 3), ...old], 997, [10, 20, 30])))
  // The list's own move for the rows put above (its margin until the scroll by the same
  // amount, a frame later): their sum, not three rows of the last height.
  const moved = host.querySelector<HTMLElement>('[data-testid="virtuoso-item-list"]')!.style.marginTop
  const state = await new Promise<StateSnapshot>(ok => ref.current!.getState(ok))
  expect(state.ranges.slice(0, 3)).toEqual([
    { startIndex: 0, endIndex: 0, size: 10 },
    { startIndex: 1, endIndex: 1, size: 20 },
    { startIndex: 2, endIndex: 2, size: 30 },
  ])
  expect(state.ranges[3]).toMatchObject({ startIndex: 3, size: 50 })
  expect(moved).toBe('60px')
})
