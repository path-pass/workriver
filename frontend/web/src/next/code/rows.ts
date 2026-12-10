// A line's diff as the rows the code view draws (page.md 5.2): each file's head, then its
// hunks' heads and lines, each line with its numbers on both sides. The service sends a file's
// two texts; the hunks are worked out here, by `diff` (jsdiff, as the service counts the lines
// it sends), with three lines of context as git gives them. A pair the line diff cannot finish
// within `GIVE_UP_MS` is given up, as the service's count is (workriver-scan `counts`): it is
// drawn as every line before removed and every line now added, true if not the shortest.
// Worked out in a worker (rows.worker.ts): a page of 4 MiB took 390 ms, and one file of 512 KiB
// rewritten 12 to 25 s, before the bound (node, load 40 to 66).
import { structuredPatch } from 'diff'
import type { FileChange } from '../api/types'

/** Why a file has no lines to show. */
export type Note = 'binary' | 'omitted' | 'noText' | 'noLines'

export type LineType = 'insert' | 'delete' | 'context'

/** One row of the diff; `file` is the file's place in the reading's list of files. */
export type Row =
  | { kind: 'file'; file: number }
  | { kind: 'note'; file: number; note: Note }
  | { kind: 'hunk'; file: number; text: string }
  | { kind: 'line'; file: number; type: LineType; text: string; old: number | null; new: number | null }

/** Lines of context around each change, as git gives them. */
const CONTEXT = 3
/** How long one file's line diff may take before it is given up: the service's bound. */
export const GIVE_UP_MS = 1000

/** A text's lines, the last one's line break not making an empty line after it. */
const linesOf = (t: string) => (t === '' ? [] : t.replace(/\n$/, '').split('\n'))

/** Every line before removed, every line now added: the change when the line diff gave up. */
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

/** The rows of file `f`, the `file`th of its reading: its head, then its hunks, or why it has none. */
export function fileRows(f: FileChange, file: number): Row[] {
  const rows: Row[] = [{ kind: 'file', file }]
  const note = noteOf(f)
  if (note !== null) return [...rows, { kind: 'note', file, note }]
  const before = f.before ?? ''
  const after = f.after ?? ''
  const hunks = structuredPatch('a', 'b', before, after, '', '', { context: CONTEXT, timeout: GIVE_UP_MS })?.hunks ?? replaced(before, after)
  if (hunks.length === 0) return [...rows, { kind: 'note', file, note: 'noLines' }]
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
export const rowsOf = (files: readonly FileChange[], first: number): Row[] => files.flatMap((f, k) => fileRows(f, first + k))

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
