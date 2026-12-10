// A reading of a line's code (page.md 5.2, 14.1): its first page when the line, the commit or
// "read again" asks for it, and its next pages one at a time when the list or the tree needs
// them. **Read when shown, never on a change notice, never on the stream's return, never
// polled** (14.3: "a diff" is read when asked): git runs for each read, bounded by this one
// line, so this is a plain read of the view's own and not a live one (api/useLive).
import { useCallback, useEffect, useRef, useState } from 'react'
import * as calls from '../api/calls'
import type { FilePatch, LineDiff } from '../api/types'
import { rowsOf, type Row } from './rows'

export interface Reading {
  /** The first page: where it was read between, the line's commits, every changed path. */
  first: LineDiff
  /** The files read so far, in the reading's order. */
  files: FilePatch[]
  rows: Row[]
  /** The row of each file's head, by its place in the reading. */
  heads: number[]
  /** Where the next page goes on from; none at the end. */
  next?: string
  /** When the first page came. */
  at: number
}

export interface ReadingState {
  reading?: Reading
  /** The first page's failure: nothing of the reading is shown. */
  error?: unknown
  /** A next page is being read. */
  paging: boolean
  /** The last next page's failure: what was read stays. */
  moreError?: unknown
}

const headsOf = (rows: Row[], from: number, heads: number[] = []) => {
  rows.forEach((r, k) => r.kind === 'file' && (heads[r.file] = from + k))
  return heads
}

/** The reading of `line` (or of its one `commit`), read again whenever `asked` changes. */
export function useReading(line: string, commit: string | undefined, asked: number) {
  const [state, setState] = useState<ReadingState & { of: string }>({ of: '', paging: false })
  // The reading the answers are for: an answer for another is dropped.
  const key = `${line}:${commit ?? ''}:${asked}`
  const current = useRef(key)
  current.current = key
  const busy = useRef(false)

  useEffect(() => {
    let alive = true
    busy.current = false
    const of = `${line}:${commit ?? ''}:${asked}`
    void (async () => {
      try {
        const [first, { parse }] = await Promise.all([calls.lineDiff(line, { commit }), import('diff2html')])
        if (!alive) return
        const rows = rowsOf(first.files.items, 0, parse)
        setState({ of, paging: false, reading: { first, files: first.files.items, rows, heads: headsOf(rows, 0), next: first.files.next, at: Date.now() } })
      } catch (error) {
        if (alive) setState({ of, paging: false, error })
      }
    })()
    return () => {
      alive = false
    }
  }, [line, commit, asked])

  /** Reads the next page, unless one is being read or the reading is at its end. */
  const more = useCallback(() => {
    const r = state.of === key ? state.reading : undefined
    if (busy.current || !r?.next) return
    busy.current = true
    const of = key
    setState(s => ({ ...s, paging: true, moreError: undefined }))
    void (async () => {
      try {
        const [page, { parse }] = await Promise.all([calls.lineDiff(line, { commit, after: r.next }), import('diff2html')])
        if (current.current !== of) return
        const rows = rowsOf(page.files.items, r.files.length, parse)
        setState(s => {
          const was = s.reading!
          return { of, paging: false, reading: { ...was, files: [...was.files, ...page.files.items], rows: [...was.rows, ...rows], heads: headsOf(rows, was.rows.length, [...was.heads]), next: page.files.next } }
        })
      } catch (moreError) {
        if (current.current === of) setState(s => ({ ...s, paging: false, moreError }))
      } finally {
        if (current.current === of) busy.current = false
      }
    })()
  }, [state, key, line, commit])

  // What another reading left is not this one's: nothing is shown until its first page comes.
  const mine: ReadingState = state.of === key ? state : { paging: false }
  return { ...mine, more }
}
