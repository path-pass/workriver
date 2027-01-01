// What the user shows of each file of a reading beyond its hunks (page.md 5.2): the lines of a
// gap (between two hunks, above the first, below the last), all of them or 20 from either end,
// or the whole file. **One read per file**: the first time more of a file is asked for, the file
// is read whole (`lines/{id}/whole`, in the reading's snapshot); every later "show" of that file
// draws more of what it holds, with no read and no git. A file over the size limit of a text
// is not read whole, and says so where its lines would be.
import { useMemo, useRef, useState } from 'react'
import * as calls from '../api/calls'
import type { First, Reading } from './reading'
import { fileRows, wholeOf, type Row, type Shown, type Whole } from './rows'

/** A file's read whole: on its way, read (null: over the size limit), or failed. */
export type WholeRead = { state: 'reading' } | { state: 'read'; whole: Whole | null } | { state: 'failed'; error: unknown }

/** How many lines "show 20" shows, and the gap over which it is offered beside "show". */
export const STEP = 20
export const LONG_GAP = 200

export type ShowHow = 'all' | 'top' | 'bottom'

interface Expanded {
  of?: First
  shown: Record<number, Shown>
  wholes: Record<number, WholeRead>
}
const NONE: Expanded = { shown: {}, wholes: {} }

export function useExpand(line: string, commit: string | undefined, r: Reading | undefined) {
  const [state, setState] = useState<Expanded>(NONE)
  // What another reading left is not this one's.
  const mine = state.of === r?.first ? state : NONE
  const asked = useRef<{ of?: First; files: Set<number> }>({ files: new Set() })
  const now = useRef(r?.first)
  now.current = r?.first

  /** Changes this reading's state, starting it afresh when the state is another reading's. */
  const change = (of: First, f: (s: Expanded) => Partial<Expanded>) =>
    setState(s => {
      const base = s.of === of ? s : { ...NONE, of }
      return { ...base, ...f(base) }
    })

  /** Reads file `file` whole, unless it is read or being read. */
  const read = (file: number) => {
    const reading = r!
    const of = reading.first
    if (asked.current.of !== of) asked.current = { of, files: new Set() }
    // The files this reading asked for: a failure frees its file in this set, whatever reading is shown then.
    const files = asked.current.files
    if (files.has(file)) return
    files.add(file)
    const done = (w: WholeRead) => now.current === of && change(of, s => ({ wholes: { ...s.wholes, [file]: w } }))
    change(of, s => ({ wholes: { ...s.wholes, [file]: { state: 'reading' } } }))
    calls.lineWhole(line, { commit, reading: of.reading!, path: reading.files[file]!.path }).then(
      a => done({ state: 'read', whole: wholeOf(a.file) }),
      error => {
        files.delete(file)
        done({ state: 'failed', error })
      },
    )
  }

  /** Shows the lines of gap `gap` of file `file`: all of them, or 20 more from its top or its bottom. */
  const show = (file: number, gap: number, how: ShowHow) => {
    read(file)
    change(r!.first, s => {
      const was = s.shown[file] ?? { whole: false, gaps: {} }
      const g = was.gaps[gap] ?? { top: 0, bottom: 0 }
      const next = how === 'all' ? { top: Infinity, bottom: g.bottom } : how === 'top' ? { ...g, top: g.top + STEP } : { ...g, bottom: g.bottom + STEP }
      return { shown: { ...s.shown, [file]: { ...was, gaps: { ...was.gaps, [gap]: next } } } }
    })
  }

  /** Shows file `file` whole, or its changes again (what was shown of its gaps is kept). */
  const whole = (file: number, on: boolean) => {
    if (on) read(file)
    change(r!.first, s => ({ shown: { ...s.shown, [file]: { gaps: s.shown[file]?.gaps ?? {}, whole: on } } }))
  }

  const { rows, heads } = useMemo(() => {
    const rows: Row[] = []
    const heads: number[] = []
    r?.views.forEach((v, f) => {
      heads[f] = rows.length
      const w = mine.wholes[f]
      for (const row of fileRows(v, f, mine.shown[f], w?.state === 'read' ? w.whole : null)) rows.push(row)
    })
    return { rows, heads }
  }, [r, mine.shown, mine.wholes])

  return { rows, heads, views: r?.views ?? [], shown: mine.shown, wholes: mine.wholes, show, whole, retry: read }
}

export type Expand = ReturnType<typeof useExpand>
