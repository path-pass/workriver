// A line's diff as the rows the code view draws (page.md 5.2): each file's head, then its
// hunks' heads and lines, each line with its numbers on both sides. The service sends a file's
// two texts; the hunks are worked out here, by `diff` (jsdiff, as the service counts the lines
// it sends), with three lines of context as git gives them.
//
// **A pair is compared line by line only up to `MAX_EDIT` lines added and removed**, a bound on
// what is computed, so a file is drawn the same on any machine: over it, the file says it is too
// different to compare line by line, and is drawn as every line before removed and every line
// now added, true if not the shortest. The line diff's cost grows with the square of that
// count: on a file of 512 KiB a side, rewritten or changed every other line, 2,000 took 0.37 to
// 0.44 s and 3,000 took 0.75 to 1.07 s (node, 10 cores at load 13); unbounded, 12 to 25 s.
// Worked out in a worker (rows.worker.ts): a page of 4 MiB with 5 % of its lines changed took
// 390 ms (load 40 to 66).
import { structuredPatch } from 'diff'
import type { FileChange } from '../api/types'

/** Why a file has no lines to show, or, `tooDifferent`, why its lines are all removed and added. */
export type Note = 'binary' | 'omitted' | 'noText' | 'noLines' | 'tooDifferent'

export type LineType = 'insert' | 'delete' | 'context'

/** One row of the diff; `file` is the file's place in the reading's list of files. */
export type Row =
  | { kind: 'file'; file: number }
  | { kind: 'note'; file: number; note: Note }
  | { kind: 'hunk'; file: number; text: string }
  | { kind: 'line'; file: number; type: LineType; text: string; old: number | null; new: number | null }

/** Lines of context around each change, as git gives them. */
const CONTEXT = 3
/** The most lines added and removed a pair is compared line by line for (see above). */
export const MAX_EDIT = 3000

/** A text's lines, the last one's line break not making an empty line after it. */
const linesOf = (t: string) => (t === '' ? [] : t.replace(/\n$/, '').split('\n'))

/** Every line before removed, every line now added: the change of a pair too different to compare. */
function replaced(before: string, after: string) {
  const old = linesOf(before)
  const now = linesOf(after)
  return [{ oldStart: 1, oldLines: old.length, newStart: 1, newLines: now.length, lines: [...old.map(l => `-${l}`), ...now.map(l => `+${l}`)] }]
}

const TYPE = { '+': 'insert', '-': 'delete', ' ': 'context' } as const

/** A hunk's head as git writes it: a side with no lines starts at the line before. */
const head = (h: { oldStart: number; oldLines: number; newStart: number; newLines: number }) =>
  `@@ -${h.oldLines === 0 ? h.oldStart - 1 : h.oldStart},${h.oldLines} +${h.newLines === 0 ? h.newStart - 1 : h.newStart},${h.newLines} @@`

/** Why `f` has no lines to show, or none when it has texts to compare. */
function noteOf(f: FileChange): Note | null {
  if (f.before_binary || f.after_binary) return 'binary'
  if (f.omitted) return 'omitted'
  if (f.before === undefined && f.after === undefined) return 'noText'
  return null
}

/**
 * The rows of file `f`, the `file`th of its reading: its head, then its hunks, or why it has
 * none; compared line by line up to `maxEdit` lines added and removed.
 */
export function fileRows(f: FileChange, file: number, maxEdit = MAX_EDIT): Row[] {
  const rows: Row[] = [{ kind: 'file', file }]
  const note = noteOf(f)
  if (note !== null) return [...rows, { kind: 'note', file, note }]
  const before = f.before ?? ''
  const after = f.after ?? ''
  const compared = structuredPatch('a', 'b', before, after, '', '', { context: CONTEXT, maxEditLength: maxEdit })
  const hunks = compared?.hunks ?? replaced(before, after)
  if (hunks.length === 0) return [...rows, { kind: 'note', file, note: 'noLines' }]
  if (compared === undefined) rows.push({ kind: 'note', file, note: 'tooDifferent' })
  for (const h of hunks) {
    rows.push({ kind: 'hunk', file, text: head(h) })
    let old = h.oldStart
    let now = h.newStart
    for (const l of h.lines) {
      // "\ No newline at end of file" says something of the line before it, and is no line.
      const type = TYPE[l[0] as keyof typeof TYPE]
      if (type === undefined) continue
      rows.push({ kind: 'line', file, type, text: l.slice(1), old: type === 'insert' ? null : old++, new: type === 'delete' ? null : now++ })
    }
  }
  return rows
}

/** The rows of a reading's files, the first of them the `first`th of the reading. */
export const rowsOf = (files: readonly FileChange[], first: number, maxEdit = MAX_EDIT): Row[] => files.flatMap((f, k) => fileRows(f, first + k, maxEdit))

/** The widest line of `rows` in characters, a tab as `TAB`: how wide the list is drawn. */
export const TAB = 4
export function widest(rows: readonly Row[]): number {
  let most = 0
  for (const r of rows) {
    if (r.kind !== 'line' && r.kind !== 'hunk') continue
    let n = 0
    for (const c of r.text) n += c === '\t' ? TAB - (n % TAB) : 1
    if (n > most) most = n
  }
  return most
}
