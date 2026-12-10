// A line's diff as the rows the code view draws (page.md 5.2). The service sends git's own
// patch of each file (14.1); it is read here by diff2html's `parse()`, as an output's diff is
// (agents/output/Diff.tsx), and nothing compares texts on the page. `parse()` read a page's
// worst patch (50 files rewritten, 3 MB) in 29 ms (node, load 20). diff2html leaves out git's
// "\ No newline at end of file", which is drawn nowhere.
//
// A file is kept as its hunks (`FileView`); its rows are made from them and from what the user
// asked to see of it (`Shown`): the lines between its hunks, above the first and below the
// last (its gaps), or the whole file. Those lines come from the one patch of the file with
// every line as context (`lines/{id}/whole`), read once; showing more of a file is then the
// page drawing more of what it holds.
import type { DiffFile } from 'diff2html/lib/types'
import type { FilePatch } from '../api/types'

/** diff2html's reading of a patch (loaded when a diff is first drawn, page.md 15 item 13). */
export type Parse = (patch: string) => DiffFile[]

/** Why a file has no lines to show. */
export type Note = 'binary' | 'omitted' | 'noLines'

export type LineType = 'insert' | 'delete' | 'context'

export interface Line {
  type: LineType
  text: string
  old: number | null
  new: number | null
  /** A removed line's added line, or an added line's removed one, whose words are compared (words.ts). */
  pair?: string
}

export interface Hunk {
  header: string
  /** The last line of the old side before the hunk, and the first after it. */
  before: number
  after: number
  lines: Line[]
}

/** A file of a reading as its patch gives it. */
export interface FileView {
  mode?: { from: string; to: string }
  note?: Note
  hunks: Hunk[]
  /** Lines outside its hunks exist: a file changed in place (not added, not deleted), with hunks. */
  gaps: boolean
}

/** One row of the diff; `file` is the file's place in the reading's list of files. */
export type Row =
  | { kind: 'file'; file: number }
  | { kind: 'mode'; file: number; from: string; to: string }
  | { kind: 'note'; file: number; note: Note }
  | { kind: 'hunk'; file: number; text: string }
  | ({ kind: 'line'; file: number } & Line)
  /** Lines not shown: gap `gap` of the file (0 above its first hunk, k after its k-th), `hidden` of them (null: not known before the file is read whole); `gap` -1 is the whole file asked for and not there yet. */
  | { kind: 'gap'; file: number; gap: number; hidden: number | null }

const HEADER = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/

/** The lines of one of diff2html's blocks, numbered on both sides, paired. */
const linesOf = (d: DiffFile['blocks'][number]): Line[] =>
  // A line's content as diff2html reads it begins with its mark (+, -, a space).
  paired(d.lines.map(l => ({ type: l.type as LineType, text: l.content.slice(1), old: l.oldNumber ?? null, new: l.newNumber ?? null })))

/**
 * `lines` with each removed line of a run directly followed by a run of added lines paired with
 * the added line in the same place of its run (the k-th with the k-th); the rest of the longer
 * run is paired with none.
 */
export function paired(lines: Line[]): Line[] {
  for (let k = 0; k < lines.length; ) {
    let d = k
    while (d < lines.length && lines[d]!.type === 'delete') d++
    let i = d
    while (i < lines.length && lines[i]!.type === 'insert') i++
    for (let n = 0; n < Math.min(d - k, i - d); n++) {
      lines[k + n]!.pair = lines[d + n]!.text
      lines[d + n]!.pair = lines[k + n]!.text
    }
    k = i > k ? i : k + 1
  }
  return lines
}

/** File `f` as its patch gives it. */
export function viewOf(f: FilePatch, parse: Parse): FileView {
  if (f.patch === undefined) return { note: 'omitted', hunks: [], gaps: false }
  // One file's patch is one file of diff2html's (a name it cannot read is never used: the path is the service's).
  const [d] = parse(f.patch)
  // diff2html types a combined diff's modes as lists; a first-parent patch has one each.
  const mode = typeof d?.oldMode === 'string' && typeof d.newMode === 'string' ? { from: d.oldMode, to: d.newMode } : undefined
  if (d?.isBinary) return { mode, note: 'binary', hunks: [], gaps: false }
  const hunks = (d?.blocks ?? []).map(b => {
    const [, start, count] = HEADER.exec(b.header)!
    const [from, n] = [Number(start), count === undefined ? 1 : Number(count)]
    // A hunk with no old line (an insertion) comes after line `from`.
    return n === 0 ? { header: b.header, before: from, after: from + 1, lines: linesOf(b) } : { header: b.header, before: from - 1, after: from + n, lines: linesOf(b) }
  })
  if (hunks.length === 0) return { mode, note: 'noLines', hunks, gaps: false }
  return { mode, hunks, gaps: f.status !== 'A' && f.status !== 'D' }
}

/** A file read whole: every line with both numbers, its context lines by their old number, its last old line. */
export interface Whole {
  lines: Line[]
  byOld: Map<number, Line>
  lastOld: number
}

/** The file read whole, or null when it was not (over the size limit of a text). */
export function wholeOf(f: FilePatch, parse: Parse): Whole | null {
  if (f.patch === undefined) return null
  const lines = (parse(f.patch)[0]?.blocks ?? []).flatMap(linesOf)
  const byOld = new Map<number, Line>()
  let lastOld = 0
  for (const l of lines) {
    if (l.old !== null) lastOld = Math.max(lastOld, l.old)
    if (l.type === 'context') byOld.set(l.old!, l)
  }
  return { lines, byOld, lastOld }
}

/** What the user asked to see of a file: its gaps' lines shown from each end, or the whole file. */
export interface Shown {
  whole: boolean
  /** By gap: how many of its lines are shown from its top and from its bottom (Infinity: all). */
  gaps: Record<number, { top: number; bottom: number }>
}

/** The old lines of gap `g` of `v`, from `start` to `end` (Infinity below the last hunk while the file's end is not known). */
export function gapOf(v: FileView, g: number, whole: Whole | null): { start: number; end: number } {
  const start = g === 0 ? 1 : v.hunks[g - 1]!.after
  const end = g === v.hunks.length ? (whole ? whole.lastOld : Infinity) : v.hunks[g]!.before
  return { start, end }
}

/** The rows of file `file`: its head, a mode it changed, then its hunks and its gaps as `shown`, or the whole file, or why it has no lines. */
export function fileRows(v: FileView, file: number, shown: Shown | undefined, whole: Whole | null): Row[] {
  const rows: Row[] = [{ kind: 'file', file }]
  if (v.mode) rows.push({ kind: 'mode', file, ...v.mode })
  if (v.note) return [...rows, { kind: 'note', file, note: v.note }]
  if (shown?.whole && v.gaps) return whole ? [...rows, ...whole.lines.map(l => ({ kind: 'line' as const, file, ...l }))] : [...rows, { kind: 'gap', file, gap: -1, hidden: null }]
  const context = (from: number, to: number) => {
    for (let n = from; n <= to; n++) rows.push({ kind: 'line', file, ...whole!.byOld.get(n)! })
  }
  const gap = (g: number) => {
    if (!v.gaps) return
    const { start, end } = gapOf(v, g, whole)
    const count = end - start + 1
    if (count <= 0) return
    if (!whole) return void rows.push({ kind: 'gap', file, gap: g, hidden: Number.isFinite(count) ? count : null })
    const { top, bottom } = shown?.gaps[g] ?? { top: 0, bottom: 0 }
    if (top + bottom >= count) return context(start, end)
    context(start, start + top - 1)
    rows.push({ kind: 'gap', file, gap: g, hidden: count - top - bottom })
    context(end - bottom + 1, end)
  }
  v.hunks.forEach((h, k) => {
    gap(k)
    rows.push({ kind: 'hunk', file, text: h.header })
    for (const l of h.lines) rows.push({ kind: 'line', file, ...l })
  })
  gap(v.hunks.length)
  return rows
}

/** A line's key in its file: what a pick holds, so it stays on the same lines when rows are shown or hidden around it. */
export const lineKey = (l: { file: number; old: number | null; new: number | null }) => `${l.file}:${l.old}:${l.new}`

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
