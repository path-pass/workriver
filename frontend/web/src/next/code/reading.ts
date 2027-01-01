// A reading of a line's code (page.md 5.2, 14.1): its first page when the line, the commit,
// "read again" or the line's first code asks for it, and its next pages one at a time when the
// list or the tree needs them. **What is shown is never read again on a change notice or the
// stream's return, and never polled** (14.3: "a diff" is read when asked): git runs for each
// read, bounded by this one line, so this is a plain read of the view's own and not a live one
// (api/useLive).
import { useCallback, useEffect, useRef, useState } from 'react'
import * as calls from '../api/calls'
import type { FilePatch, LineDiff } from '../api/wire'
import { viewOf, type FileView } from './rows'
import type { Words } from './words'

/** A file of a reading as it is kept: its patch is let go once read into its rows (`views`). */
export type Listed = Omit<FilePatch, 'patch'>
const listed = ({ patch: _, ...f }: FilePatch): Listed => f

/** The first page as it is kept: where it was read between, the line's commits, the changed paths, the reading's position; its files are in `files`. */
export type First = Omit<LineDiff, 'files'>

export interface Reading {
  first: First
  /** The files read so far, in the reading's order, without their patches. */
  files: Listed[]
  views: FileView[]
  /** Where the next page goes on from; none at the end. */
  next?: string
  /** When the first page came. */
  at: number
  /** jsdiff's word diff, loaded with the first page. */
  words: Words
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

/** The reading of `line` (or of its one `commit`), read again whenever `asked` changes. */
export function useReading(line: string, commit: string | undefined, asked: number) {
  // Each read of a first page starts a reading of its own (`gen`, never the same twice); an
  // answer of another reading is dropped, even one of the same line, commit and `asked` that
  // was left and come back to; a next page is asked once at a time per reading.
  const [state, setState] = useState<ReadingState & { of: string; gen: number }>({ of: '', gen: 0, paging: false })
  const key = `${line}:${commit ?? ''}:${asked}`
  const gens = useRef(0)
  const paging = useRef<number | null>(null)

  useEffect(() => {
    const gen = ++gens.current
    setState({ of: `${line}:${commit ?? ''}:${asked}`, gen, paging: false })
    void (async () => {
      try {
        const [first, { diffWordsWithSpace: words }] = await Promise.all([calls.lineDiff(line, { commit }), import('diff')])
        const views = first.files.items.map(viewOf)
        const { files, ...head } = first
        setState(s => (s.gen !== gen ? s : { ...s, reading: { first: head, files: files.items.map(listed), views, next: files.next, at: Date.now(), words } }))
      } catch (error) {
        setState(s => (s.gen !== gen ? s : { ...s, error }))
      }
    })()
  }, [line, commit, asked])

  /** Reads the next page, unless one is being read or the reading is at its end. */
  const more = useCallback(() => {
    const { gen, reading: r } = state
    if (state.of !== key || paging.current === gen || !r?.next) return
    paging.current = gen
    setState(s => (s.gen !== gen ? s : { ...s, paging: true, moreError: undefined }))
    void (async () => {
      try {
        const page = await calls.lineDiff(line, { commit, after: r.next })
        const views = page.files.items.map(viewOf)
        setState(s => {
          if (s.gen !== gen) return s
          const was = s.reading!
          return { ...s, paging: false, reading: { ...was, files: [...was.files, ...page.files.items.map(listed)], views: [...was.views, ...views], next: page.files.next } }
        })
      } catch (moreError) {
        setState(s => (s.gen !== gen ? s : { ...s, paging: false, moreError }))
      } finally {
        if (paging.current === gen) paging.current = null
      }
    })()
  }, [state, key, line, commit])

  // What another reading left is not this one's: nothing is shown until its first page comes.
  const mine: ReadingState = state.of === key ? state : { paging: false }
  return { ...mine, more }
}
