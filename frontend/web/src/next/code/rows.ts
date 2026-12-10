// A line's diff as the rows the code view draws (page.md 5.2). The service sends git's own
// patch of each file (14.1); it is read here by lib/patch.ts, as an output's diff is
// (agents/output/Diff.tsx), and nothing compares texts on the page. git's "\ No newline at end
// of file" is drawn after the line it follows, on its side.
//
// A file is kept as its hunks (`FileView`); its rows are made from them and from what the user
// asked to see of it (`Shown`): the lines between its hunks, above the first and below the
// last (its gaps), or the whole file. Those lines come from the one patch of the file with
// every line as context (`lines/{id}/whole`), read once; showing more of a file is then the
// page drawing more of what it holds.
import type { FilePatch } from '../api/types'
import { readPatch, type PatchFile, type PatchLine } from '../lib/patch'

/** Why a file has no lines to show. */
export type Note = 'binary' | 'omitted' | 'noLines'

export type { LineType } from '../lib/patch'
import type { LineType } from '../lib/patch'

export interface Line extends PatchLine {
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
  /** git's lines about the file but `index` (a mode, a binary file), as written. */
  heads: string[]
  /** The patch's lines when the reader does not account for it whole (lib/patch.ts): drawn as plain text, nothing else is. */
  plain?: string[]
  note?: Note
  hunks: Hunk[]
  /** Lines outside its hunks exist: a file changed in place (not added, deleted, or of another kind), with hunks. */
  gaps: boolean
}

/** One row of the diff; `file` is the file's place in the reading's list of files. */
export type Row =
  | { kind: 'file'; file: number }
  | { kind: 'head'; file: number; text: string }
  | { kind: 'plain'; file: number; text: string }
  | { kind: 'note'; file: number; note: Note }
  | { kind: 'hunk'; file: number; text: string }
  | ({ kind: 'line'; file: number } & Line)
  /** git's line about a missing newline, after the line of side `type` it follows. */
  | { kind: 'eol'; file: number; type: LineType }
  /** Lines not shown: gap `gap` of the file (0 above its first hunk, k after its k-th), `hidden` of them (null: not known before the file is read whole); `gap` -1 is the whole file asked for and not there yet. */
  | { kind: 'gap'; file: number; gap: number; hidden: number | null }

/** git's patch of a file the page has read already, as `viewOf` read it: one more context changes nothing the reader looks at. */
const read = (patch: string): PatchFile[] => {
  const files = readPatch(patch)
  if (!files) throw new Error('git’s patch of a file read whole was not read, though its patch was')
  return files
}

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

/** File `f` as its patch gives it, or as plain text when the reader does not account for it whole. */
export function viewOf(f: FilePatch): FileView {
  if (f.patch === undefined) return { heads: [], note: 'omitted', hunks: [], gaps: false }
  // One file's patch is git's section of it, or two for a type change (the old kind deleted, the
  // new added); a name is never read from it: the path is the service's.
  const sections = readPatch(f.patch)
  if (!sections) return { heads: [], plain: plainOf(f.patch), hunks: [], gaps: false }
  const heads = sections.flatMap(d => d.heads)
  // A binary side is said so; a type change's other side keeps its lines beside it.
  const binary = sections.some(d => d.binary)
  const hunks = sections.flatMap(d => d.hunks).map(h => {
    const lines = paired(h.lines)
    // A hunk with no old line (an insertion) comes after line `old`.
    return h.oldCount === 0 ? { header: h.header, before: h.old, after: h.old + 1, lines } : { header: h.header, before: h.old - 1, after: h.old + h.oldCount, lines }
  })
  if (binary) return { heads, note: 'binary', hunks, gaps: false }
  if (hunks.length === 0) return { heads, note: 'noLines', hunks, gaps: false }
  // Only a file changed in place has lines outside its hunks.
  return { heads, hunks, gaps: f.status === 'M' }
}

/** A text's lines, cut at its line feeds alone. */
const plainOf = (text: string) => {
  const lines = text.split('\n')
  if (lines.at(-1) === '') lines.pop()
  return lines
}

/** A file read whole: every line with both numbers, its context lines by their old number, its last old line. */
export interface Whole {
  lines: Line[]
  byOld: Map<number, Line>
  lastOld: number
}

/** The file read whole, or null when it was not (over the size limit of a text). */
export function wholeOf(f: FilePatch): Whole | null {
  if (f.patch === undefined) return null
  const lines: Line[] = paired((read(f.patch)[0]?.hunks ?? []).flatMap(h => h.lines))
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

/** Line `l`'s rows: its own, and git's line about a missing newline after it. */
const lineRows = (file: number, l: Line): Row[] => (l.noNewline ? [{ kind: 'line', file, ...l }, { kind: 'eol', file, type: l.type }] : [{ kind: 'line', file, ...l }])

/** The rows of file `file`: its head, a mode it changed, then its hunks and its gaps as `shown`, or the whole file, or why it has no lines. */
export function fileRows(v: FileView, file: number, shown: Shown | undefined, whole: Whole | null): Row[] {
  const rows: Row[] = [{ kind: 'file', file }]
  if (v.plain) return [...rows, ...v.plain.map(text => ({ kind: 'plain' as const, file, text }))]
  for (const text of v.heads) rows.push({ kind: 'head', file, text })
  if (v.note) rows.push({ kind: 'note', file, note: v.note })
  if (v.hunks.length === 0) return rows
  if (shown?.whole && v.gaps) return whole ? [...rows, ...whole.lines.flatMap(l => lineRows(file, l))] : [...rows, { kind: 'gap', file, gap: -1, hidden: null }]
  const context = (from: number, to: number) => {
    for (let n = from; n <= to; n++) rows.push(...lineRows(file, whole!.byOld.get(n)!))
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
    for (const l of h.lines) rows.push(...lineRows(file, l))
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
    if (r.kind !== 'line' && r.kind !== 'hunk' && r.kind !== 'plain') continue
    let n = 0
    for (const c of r.text) n += c === '\t' ? TAB - (n % TAB) : 1
    if (n > most) most = n
  }
  return most
}
