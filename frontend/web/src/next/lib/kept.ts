// A list that keeps its rows while it is open (page.md 10): the rows it was opened with, in that
// order, each as it is now. A row that left keeps its place as it was last read, settled; one
// that came is held. Both until the reader opens the list again: `again`, a new `opening`, their
// own act on a row (`own`) once it is done and read, or a new mounting. `take` takes in one alone.
import { useLayoutEffect, useRef, useState } from 'react'

const NONE: ReadonlySet<string> = new Set()
type Way = 'comes' | 'goes'

/**
 * `rows`: as they are now, undefined until they are read: the list opens with the first answer.
 * `opening`: another value of it is another opening, for a list the reader reads again by hand.
 */
export function useKept<T>(rows: readonly T[] | undefined, key: (r: T) => string, opening: unknown = null) {
  const [opened, setOpened] = useState<readonly T[] | null>(null)
  const [at, setAt] = useState(opening)
  const [answered, setAnswered] = useState(NONE)
  const [owned, setOwned] = useState<ReadonlyMap<string, Way>>(new Map())
  const last = useRef<ReadonlyMap<string, T>>(new Map())
  const now = new Map((rows ?? []).map(r => [key(r), r]))
  const drawn = opened ?? rows ?? []
  const look = (first: T) => {
    const k = key(first)
    return { row: now.get(k) ?? last.current.get(k) ?? first, first, settled: !now.has(k), here: answered.has(k) }
  }
  const shown = drawn.map(look)
  const kept = new Set(drawn.map(key))
  const came = [...now.keys()].filter(k => !kept.has(k))
  const left = [...kept].filter(k => !now.has(k))
  const stay = [...kept].filter(k => now.has(k))
  /** Those drawn and, each after the one it is read after, those that came since; of these, only `one`. */
  const placed = (one?: string) => {
    const all = [...drawn]
    const there = new Set(kept)
    ;(rows ?? []).forEach((r, i) => {
      const k = key(r)
      if (kept.has(k) || (one !== undefined && k !== one)) return
      const before = rows!.slice(0, i).findLast(x => there.has(key(x)))
      all.splice(before === undefined ? 0 : all.findIndex(x => key(x) === key(before)) + 1, 0, r)
      there.add(k)
    })
    return all
  }
  const again = () => {
    setOpened(rows ?? [])
    setAt(opening)
    setAnswered(NONE)
  }
  // The reader's own acts that this read shows; the others still wait for theirs.
  const seen = rows === undefined ? [] : [...owned].filter(([k, way]) => now.has(k) === (way === 'comes')).map(([k]) => k)
  if (seen.length > 0) setOwned(new Map([...owned].filter(([k]) => !seen.includes(k))))
  if (rows !== undefined && (opened === null || at !== opening || [...came, ...left].some(k => seen.includes(k)))) again()
  useLayoutEffect(() => {
    last.current = new Map(shown.map(s => [key(s.row), s.row]))
  })
  return {
    /** The rows to draw. `first`: as the list opened with it; `settled`: gone from the read; `here`: by the reader's act in this list. */
    shown,
    came,
    left,
    /** Whether the rows that stayed are read in another order. */
    reordered: [...now.keys()].filter(k => kept.has(k)).some((k, i) => k !== stay[i]),
    settle: (row: T) => setAnswered(m => new Set(m).add(key(row))),
    /** The reader themselves added or removed the row `k` (its write succeeded): the list is drawn anew once that is read. */
    own: (k: string, way: Way) => setOwned(o => new Map(o).set(k, way)),
    again,
    /** Every row in its place, those that came since with them. */
    all: () => placed().map(look),
    /** Takes in `k`, which came since, and no other. */
    take: (k: string) => setOpened(placed(k)),
  }
}

/** What "list changed" says of `lists` (Placed.tsx's Redraw): how many rows come, go or change list; 0 for another order alone; null for nothing. */
export function changes(...lists: { came: string[]; left: string[]; reordered: boolean }[]): number | null {
  const differ = new Set(lists.flatMap(l => [...l.came, ...l.left])).size
  return differ > 0 || lists.some(l => l.reordered) ? differ : null
}
