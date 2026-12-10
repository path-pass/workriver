// A unified diff read into files, hunks and lines: git's patch of a line's file (the code view,
// page.md 5.2) and an output's diff as an adapter writes it (5.3). A file's text is an agent's,
// so nothing in it may become structure: the text is cut at its line breaks (LF) alone, a CR is
// a character of its line, and a hunk holds exactly the lines its head counts, each read by its
// first character. diff2html's `parse()` was turned down here: it turns every CR into a line
// break and deletes git's "\ No newline at end of file" text anywhere in the patch before it
// reads it, so a file's text could hide lines or pass an added line as context.
//
// One rule: the reader accounts for every line it is given, or reads none of it (null), and the
// caller then shows the patch whole as plain text. Every line is one of: a file's start
// (`diff --git`, or `---` then `+++`), one of git's lines about the file (a mode, a rename or a
// copy and its similarity, `index`, a binary file's line: kept in `heads` as written, but
// `index`, which says no change of its own), a hunk's head, a line a hunk counts, or git's
// "\ No newline at end of file" right after one (kept on that line: drawn after it). A name is decoded from git's C-quoting, and
// git's names of one file must agree (as git apply requires). Anything else, a binary patch's
// data among it, is not read.

export type LineType = 'insert' | 'delete' | 'context'

export interface PatchLine {
  type: LineType
  /** The line without its mark. */
  text: string
  old: number | null
  new: number | null
  /** git's "\\ No newline at end of file" follows it: the line ends its side's file (both, for a context line) without a line feed. */
  noNewline?: true
}

export interface PatchHunk {
  /** Its head line as written, a function's text after it included. */
  header: string
  old: number
  oldCount: number
  new: number
  newCount: number
  lines: PatchLine[]
}

export interface PatchFile {
  /** Its names (`/dev/null` for a side that is not there), decoded, without git's a/ and b/. */
  from?: string
  to?: string
  /** A side's mode, from `old mode` or `deleted file mode`, and `new mode` or `new file mode`. */
  oldMode?: string
  newMode?: string
  /** git's lines about the file but `index`, as written: drawn as they are. */
  heads: string[]
  binary: boolean
  hunks: PatchHunk[]
}

const HEAD = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/
/** git's line about a missing newline, as git writes it: drawn after the line it follows. */
export const NO_EOL = '\\ No newline at end of file'
const MODE = /^(old mode|new mode|deleted file mode|new file mode) ([0-7]{6})$/
const NAMED = /^(rename from|rename to|copy from|copy to) (.+)$/
const SIMILAR = /^(similarity index|dissimilarity index) \d{1,3}%$/
const INDEX = /^index [0-9a-f]+\.\.[0-9a-f]+(?: [0-7]{6})?$/

const ESCAPES: Record<string, number> = { a: 7, b: 8, t: 9, n: 10, v: 11, f: 12, r: 13, '"': 34, '\\': 92 }

/** The C-quoted name at the start of `s` (git's quote_c_style) and where it ends, or null when it is not one. */
export function unquote(s: string): { name: string; end: number } | null {
  if (s[0] !== '"') return null
  const bytes: number[] = []
  const utf8 = new TextEncoder()
  for (let k = 1; k < s.length; k++) {
    const c = s[k]!
    if (c === '"') return { name: new TextDecoder().decode(new Uint8Array(bytes)), end: k + 1 }
    if (c !== '\\') {
      const ch = String.fromCodePoint(s.codePointAt(k)!)
      bytes.push(...utf8.encode(ch))
      k += ch.length - 1
      continue
    }
    const e = s[++k]
    if (e !== undefined && e in ESCAPES) bytes.push(ESCAPES[e]!)
    else if (/^[0-3][0-7]{2}$/.test(s.slice(k, k + 3))) bytes.push(parseInt(s.slice(k, k + 3), 8)), (k += 2)
    else return null
  }
  return null
}

/** A name as a line gives it: quoted or as it is, git's tab after a name with a space left out; null when its quoting is broken. */
const decoded = (s: string): string | null => {
  const n = s.endsWith('\t') ? s.slice(0, -1) : s
  if (!n.startsWith('"')) return n
  const q = unquote(n)
  return q && q.end === n.length ? q.name : null
}

/** A `---` or `+++` name without its prefix `p` (git's a/ or b/; an adapter's may have none). */
const sideOf = (s: string, p: string, git: boolean): string | null => {
  const n = decoded(s)
  if (n === null || n === '/dev/null') return n
  if (n.startsWith(p)) return n.slice(p.length)
  return git ? null : n
}

/** The pairs of names `diff --git` may hold: one when a name is quoted, else one per space that may part them. */
function pairs(rest: string): [string, string][] {
  const out: [string, string][] = []
  const second = (a: string, b: string) => {
    const r = b.startsWith('"') ? decoded(b) : b
    if (r !== null && a.startsWith('a/') && r.startsWith('b/')) out.push([a.slice(2), r.slice(2)])
  }
  if (rest.startsWith('"')) {
    const q = unquote(rest)
    if (q && rest[q.end] === ' ') second(q.name, rest.slice(q.end + 1))
    return out
  }
  for (let k = rest.indexOf(' '); k >= 0; k = rest.indexOf(' ', k + 1)) second(rest.slice(0, k), rest.slice(k + 1))
  return out
}

interface Reading extends PatchFile {
  /** `diff --git`'s names as written; undefined for a file that starts at `---`. */
  git?: string
  /** What a line has set: a kind of head once, a name from `---`/`+++` and from a rename or copy. */
  seen: Set<string>
  named: { from?: string; to?: string }
}

/** `f`'s names settled, or false when git's lines of it disagree or name it nowhere. */
function settled(f: Reading): boolean {
  const pick = (a: string | undefined, b: string | undefined) => (a !== undefined && b !== undefined && a !== b ? false : (a ?? b))
  const from = pick(f.named.from, f.from)
  const to = pick(f.named.to, f.to)
  if (from === false || to === false) return false
  ;[f.from, f.to] = [from, to]
  if (f.git === undefined) return true
  const ps = pairs(f.git)
  const x = from !== undefined && from !== '/dev/null' ? from : to
  const y = to !== undefined && to !== '/dev/null' ? to : from
  if (x !== undefined) return ps.some(([a, b]) => a === x && b === y)
  const same = ps.filter(([a, b]) => a === b)
  if (same.length !== 1) return false
  f.from = f.to = same[0]![0]
  return true
}

/** The files of `text`, or null when a line of it is not accounted for (the rule above). */
export function readPatch(text: string): PatchFile[] | null {
  const lines = text.split('\n')
  if (lines.at(-1) === '') lines.pop()
  const files: PatchFile[] = []
  let f: Reading | undefined
  // Where the reader stands in `f`: its heads, between its --- and +++, its hunks, or past a binary file's line.
  let at: 'heads' | 'names' | 'hunks' | 'binary' = 'heads'
  const start = (git?: string) => {
    if (f && !settled(f)) return false
    f = { binary: false, heads: [], hunks: [], git, seen: new Set(), named: {} }
    files.push(f)
    at = 'heads'
    return true
  }
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i]!
    if (line.startsWith('diff --git ')) {
      if (!start(line.slice('diff --git '.length))) return null
      continue
    }
    if (line.startsWith('--- ') && (!f || at !== 'names')) {
      // A file's own names under git's head, else a file of its own (an adapter's diff).
      if (!f || at !== 'heads' || f.git === undefined) {
        if (!start()) return null
      }
      const g = f!
      const from = sideOf(line.slice(4), 'a/', g.git !== undefined)
      if (from === null || g.seen.has('---')) return null
      g.seen.add('---')
      g.from = from
      at = 'names'
      continue
    }
    if (!f) return null
    if (at === 'names') {
      const to = line.startsWith('+++ ') ? sideOf(line.slice(4), 'b/', f.git !== undefined) : null
      if (to === null) return null
      f.to = to
      at = 'hunks'
      continue
    }
    if (line.startsWith('@@')) {
      if (at !== 'hunks') return null
      const m = HEAD.exec(line)
      if (!m) return null
      const hunk: PatchHunk = { header: line, old: Number(m[1]), oldCount: m[2] === undefined ? 1 : Number(m[2]), new: Number(m[3]), newCount: m[4] === undefined ? 1 : Number(m[4]), lines: [] }
      let [o, n, olds, news] = [hunk.old, hunk.new, hunk.oldCount, hunk.newCount]
      // git's line about a missing newline stands right after a line of the hunk, once.
      let after = false
      while (olds > 0 || news > 0) {
        i++
        if (i >= lines.length) return null
        const l = lines[i]!
        const mark = l.charAt(0)
        if (mark === '\\') {
          if (l !== NO_EOL || !after) return null
          hunk.lines.at(-1)!.noNewline = true
          after = false
          continue
        }
        // An empty line is a blank context line: git writes it so under diff.suppressBlankEmpty.
        if (mark === ' ' || l === '') hunk.lines.push({ type: 'context', text: l.slice(1), old: o++, new: n++ }), olds--, news--
        else if (mark === '-') hunk.lines.push({ type: 'delete', text: l.slice(1), old: o++, new: null }), olds--
        else if (mark === '+') hunk.lines.push({ type: 'insert', text: l.slice(1), old: null, new: n++ }), news--
        else return null
        if (olds < 0 || news < 0) return null
        after = true
      }
      if (after && lines[i + 1] === NO_EOL) i++, (hunk.lines.at(-1)!.noNewline = true)
      f.hunks.push(hunk)
      continue
    }
    // One of git's lines about the file: only among its heads, each kind once.
    if (at !== 'heads') return null
    const mode = MODE.exec(line)
    const named = NAMED.exec(line)
    const kind = mode?.[1] ?? named?.[1] ?? SIMILAR.exec(line)?.[1] ?? (INDEX.test(line) ? 'index' : line.startsWith('Binary files ') && line.endsWith(' differ') ? 'binary' : null)
    if (kind === null || f.git === undefined || f.seen.has(kind)) return null
    f.seen.add(kind)
    if (kind === 'index') continue
    f.heads.push(line)
    if (mode) {
      const side = mode[1] === 'old mode' || mode[1] === 'deleted file mode' ? 'oldMode' : 'newMode'
      if (f[side] !== undefined) return null
      f[side] = mode[2]
    } else if (named) {
      const name = decoded(named[2]!)
      if (name === null) return null
      const side = named[1]!.endsWith('from') ? 'from' : 'to'
      if (f.named[side] !== undefined) return null
      f.named[side] = name
    } else if (kind === 'binary') {
      f.binary = true
      at = 'binary'
    }
  }
  if (at === 'names' || (f && !settled(f))) return null
  return files.map(({ from, to, oldMode, newMode, heads, binary, hunks }) => ({ from, to, oldMode, newMode, heads, binary, hunks }))
}
