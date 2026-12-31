// Picked lines of the diff (page.md 5.2, 13): a press on a line's numbers picks it, a drag over
// the numbers picks the lines it passes, Shift and a press extends the pick from where it
// began; by the keyboard the same through `at` (DiffList). A pick stays in one file, and may
// span its hunks and the lines shown between them. It holds its two ends by their lines (not
// their rows), so lines shown or hidden around it leave it on the same lines; an end no longer
// shown ends it. Esc or a press anywhere but the numbers and the pick's own buttons clears it.
// Dragging over the code selects its text as a page does.
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { ofInputMethod } from '@/lib/keys'
import type { LineRow } from './pick'
import { lineKey, type Row } from './rows'

/** What the pick keeps: a press elsewhere clears it. */
export const KEEP = '[data-gutter],[data-pick-actions]'

/** The pick in `rows` of the reading `of`: another reading's pick is none. */
export function usePick(rows: readonly Row[], of: object) {
  const [held, setHeld] = useState<{ of: object; file: number; anchor: string; end: string } | null>(null)
  const dragging = useRef(false)
  // The pick's ends as rows of `rows`; none when either is not shown.
  const pick = useMemo(() => {
    if (held === null || held.of !== of) return null
    let anchor = -1
    let end = -1
    rows.forEach((r, k) => {
      if (r.kind !== 'line' || r.file !== held.file) return
      const key = lineKey(r)
      if (key === held.anchor) anchor = k
      if (key === held.end) end = k
    })
    return anchor < 0 || end < 0 ? null : { anchor, end }
  }, [rows, held, of])
  const lo = pick && Math.min(pick.anchor, pick.end)
  const hi = pick && Math.max(pick.anchor, pick.end)
  const keyOf = (k: number) => lineKey(rows[k] as LineRow)

  /** The row of the pick's last line, where its buttons stand. */
  const last = pick === null ? null : hi
  const isPicked = (k: number) => pick !== null && k >= lo! && k <= hi! && rows[k]!.kind === 'line'
  const lines = (): LineRow[] => (pick === null ? [] : (rows.slice(lo!, hi! + 1).filter(r => r.kind === 'line') as LineRow[]))

  /** Picks row `k`, or extends the pick to it (in another file: picks it alone). */
  const at = (k: number, extend: boolean) =>
    setHeld(p => (extend && pick && p && p.file === rows[k]!.file ? { ...p, end: keyOf(k) } : { of, file: rows[k]!.file, anchor: keyOf(k), end: keyOf(k) }))
  const down = (k: number, shift: boolean) => {
    dragging.current = true
    at(k, shift)
  }
  const over = (k: number) => {
    if (!dragging.current) return
    setHeld(p => (p && p.file === rows[k]!.file ? { ...p, end: keyOf(k) } : p))
  }
  const clear = useCallback(() => setHeld(null), [])

  // An end no longer shown, or another reading: the pick ends.
  useEffect(() => {
    if (held !== null && pick === null) setHeld(null)
  }, [held, pick])
  useEffect(() => {
    const up = () => (dragging.current = false)
    window.addEventListener('mouseup', up)
    return () => window.removeEventListener('mouseup', up)
  }, [])
  useEffect(() => {
    if (pick === null) return
    const key = (e: KeyboardEvent) => e.key === 'Escape' && !ofInputMethod(e) && clear()
    const press = (e: MouseEvent) => !(e.target instanceof Element && e.target.closest(KEEP)) && clear()
    document.addEventListener('keydown', key)
    document.addEventListener('mousedown', press)
    return () => {
      document.removeEventListener('keydown', key)
      document.removeEventListener('mousedown', press)
    }
  }, [pick === null, clear]) // eslint-disable-line react-hooks/exhaustive-deps -- listening while something is picked

  return { last, isPicked, lines, at, down, over, clear, any: pick !== null, file: pick === null ? null : held!.file }
}
