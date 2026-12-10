// A line's diff as the rows the code view draws (page.md 5.2): each file's head, then its
// hunks' heads and lines, each line with its numbers on both sides. The service sends git's
// own patch of each file (14.1); it is read here by diff2html's `parse()`, as an output's diff
// is (agents/output/Diff.tsx), and nothing compares texts on the page. `parse()` read a page's
// worst patch (50 files rewritten, 3 MB) in 29 ms (node, load 20). diff2html leaves out git's
// "\ No newline at end of file", which is drawn nowhere.
import type { DiffFile } from 'diff2html/lib/types'
import type { FilePatch } from '../api/types'

/** diff2html's reading of a patch (loaded when a diff is first drawn, page.md 15 item 13). */
export type Parse = (patch: string) => DiffFile[]

/** Why a file has no lines to show. */
export type Note = 'binary' | 'omitted' | 'noLines'

export type LineType = 'insert' | 'delete' | 'context'

/** One row of the diff; `file` is the file's place in the reading's list of files. */
export type Row =
  | { kind: 'file'; file: number }
  | { kind: 'mode'; file: number; from: string; to: string }
  | { kind: 'note'; file: number; note: Note }
  | { kind: 'hunk'; file: number; text: string }
  | { kind: 'line'; file: number; type: LineType; text: string; old: number | null; new: number | null }

/** The rows of file `f`, the `file`th of its reading: its head, a mode it changed, then its hunks, or why it has none. */
export function fileRows(f: FilePatch, file: number, parse: Parse): Row[] {
  const rows: Row[] = [{ kind: 'file', file }]
  if (f.patch === undefined) return [...rows, { kind: 'note', file, note: 'omitted' }]
  // One file's patch is one file of diff2html's (a name it cannot read is never used: the path is the service's).
  const [d] = parse(f.patch)
  // diff2html types a combined diff's modes as lists; a first-parent patch has one each.
  if (typeof d?.oldMode === 'string' && typeof d.newMode === 'string') rows.push({ kind: 'mode', file, from: d.oldMode, to: d.newMode })
  if (d?.isBinary) return [...rows, { kind: 'note', file, note: 'binary' }]
  const blocks = d?.blocks ?? []
  if (blocks.length === 0) return [...rows, { kind: 'note', file, note: 'noLines' }]
  for (const b of blocks) {
    rows.push({ kind: 'hunk', file, text: b.header })
    for (const l of b.lines) {
      // A line's content as diff2html reads it begins with its mark (+, -, a space).
      rows.push({ kind: 'line', file, type: l.type as LineType, text: l.content.slice(1), old: l.oldNumber ?? null, new: l.newNumber ?? null })
    }
  }
  return rows
}

/** The rows of a reading's files, the first of them the `first`th of the reading. */
export const rowsOf = (files: readonly FilePatch[], first: number, parse: Parse): Row[] => files.flatMap((f, k) => fileRows(f, first + k, parse))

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
