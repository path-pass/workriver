// Picked lines of the diff (page.md 5.2, 13): a press on a line's numbers picks it, a drag over
// the numbers picks the lines it passes, Shift and a press extends the pick from where it
// began; by the keyboard the same through `at` (DiffList). A pick stays in one file. Esc or a press anywhere but the numbers and the
// pick's own buttons clears it. Dragging over the code selects its text as a page does.
import { useCallback, useEffect, useRef, useState } from 'react'
import type { LineRow } from './pick'
import type { Row } from './rows'

/** What the pick keeps: a press elsewhere clears it. */
export const KEEP = '[data-gutter],[data-pick-actions]'

export function usePick(rows: readonly Row[]) {
  const [pick, setPick] = useState<{ anchor: number; end: number } | null>(null)
  const dragging = useRef(false)
  const lo = pick && Math.min(pick.anchor, pick.end)
  const hi = pick && Math.max(pick.anchor, pick.end)

  /** The row of the pick's last line, where its buttons stand. */
  const last = pick === null ? null : hi
  const isPicked = (k: number) => pick !== null && k >= lo! && k <= hi! && rows[k]!.kind === 'line'
  const lines = (): LineRow[] => (pick === null ? [] : (rows.slice(lo!, hi! + 1).filter(r => r.kind === 'line') as LineRow[]))

  /** Picks row `k`, or extends the pick to it (in another file: picks it alone). */
  const at = (k: number, extend: boolean) =>
    setPick(p => (extend && p && rows[p.anchor]!.file === rows[k]!.file ? { anchor: p.anchor, end: k } : { anchor: k, end: k }))
  const down = (k: number, shift: boolean) => {
    dragging.current = true
    at(k, shift)
  }
  const over = (k: number) => {
    if (!dragging.current) return
    setPick(p => (p && rows[p.anchor]!.file === rows[k]!.file ? { anchor: p.anchor, end: k } : p))
  }
  const clear = useCallback(() => setPick(null), [])

  useEffect(() => {
    const up = () => (dragging.current = false)
    window.addEventListener('mouseup', up)
    return () => window.removeEventListener('mouseup', up)
  }, [])
  useEffect(() => {
    if (pick === null) return
    const key = (e: KeyboardEvent) => e.key === 'Escape' && clear()
    const press = (e: MouseEvent) => !(e.target instanceof Element && e.target.closest(KEEP)) && clear()
    document.addEventListener('keydown', key)
    document.addEventListener('mousedown', press)
    return () => {
      document.removeEventListener('keydown', key)
      document.removeEventListener('mousedown', press)
    }
  }, [pick === null, clear]) // eslint-disable-line react-hooks/exhaustive-deps -- listening while something is picked

  return { last, isPicked, lines, at, down, over, clear, any: pick !== null, file: pick === null ? null : rows[pick.anchor]!.file }
}
