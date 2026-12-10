// A unified diff read into files, hunks and lines: git's patch of a line's file (the code view,
// page.md 5.2) and an output's diff as an adapter writes it (5.3). A file's text is an agent's,
// so nothing in it may become structure: the text is cut at its line breaks (LF) alone, a CR is
// a character of its line, and a hunk holds exactly the lines its head counts, each read by its
// first character. Outside a hunk a line is a head: `diff --git` or a `---` after a hunk starts
// a file. diff2html's `parse()` was turned down here: it turns every CR into a line break and
// deletes git's "\ No newline at end of file" text anywhere in the patch before it reads it, so
// a file's text could hide lines or pass an added line as context.

export type LineType = 'insert' | 'delete' | 'context'

export interface PatchLine {
  type: LineType
  /** The line without its mark. */
  text: string
  old: number | null
  new: number | null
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
  /** Its names as `---` and `+++` give them (`/dev/null` for a side that is not there), without git's a/ and b/. */
  from?: string
  to?: string
  /** A side's mode, from `old mode` or `deleted file mode`, and `new mode` or `new file mode`. */
  oldMode?: string
  newMode?: string
  binary: boolean
  hunks: PatchHunk[]
}

const HEAD = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/

/** A name of `---` or `+++`: git's prefix and the tab it writes after a name with a space left out. */
const nameOf = (s: string) => {
  const n = s.endsWith('\t') ? s.slice(0, -1) : s
  return n === '/dev/null' ? n : n.replace(/^[ab]\//, '')
}

/** The files of `text`, or null when it is not a patch (a line of no kind, a hunk cut short). */
export function readPatch(text: string): PatchFile[] | null {
  const lines = text.split('\n')
  if (lines.at(-1) === '') lines.pop()
  const files: PatchFile[] = []
  let f: PatchFile | undefined
  const start = () => {
    f = { binary: false, hunks: [] }
    files.push(f)
    return f
  }
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i]!
    if (line.startsWith('diff --git ')) {
      const g = start()
      // Names for a file with no `---` (a mode, a binary file): read only when both are the same path.
      const both = line.slice('diff --git '.length)
      const half = (both.length - 1) / 2
      if (both.startsWith('a/') && both.slice(half + 1).startsWith('b/') && both.slice(2, half) === both.slice(half + 3)) g.from = g.to = both.slice(2, half)
      continue
    }
    if (line.startsWith('--- ')) {
      const g = !f || f.hunks.length > 0 || f.binary ? start() : f
      g.from = nameOf(line.slice(4))
      continue
    }
    if (!f) return null
    if (line.startsWith('+++ ')) f.to = nameOf(line.slice(4))
    else if (line.startsWith('old mode ') || line.startsWith('deleted file mode ')) f.oldMode = line.slice(line.lastIndexOf(' ') + 1)
    else if (line.startsWith('new mode ') || line.startsWith('new file mode ')) f.newMode = line.slice(line.lastIndexOf(' ') + 1)
    else if (line.startsWith('Binary files ') || line === 'GIT binary patch') f.binary = true
    else if (line.startsWith('@@')) {
      const m = HEAD.exec(line)
      if (!m) return null
      const hunk: PatchHunk = { header: line, old: Number(m[1]), oldCount: m[2] === undefined ? 1 : Number(m[2]), new: Number(m[3]), newCount: m[4] === undefined ? 1 : Number(m[4]), lines: [] }
      let [o, n, olds, news] = [hunk.old, hunk.new, hunk.oldCount, hunk.newCount]
      while (olds > 0 || news > 0) {
        i++
        if (i >= lines.length) return null
        const l = lines[i]!
        const mark = l.charAt(0)
        if (mark === '\\') continue
        // An empty line is a blank context line: git writes it so under diff.suppressBlankEmpty.
        if (mark === ' ' || l === '') hunk.lines.push({ type: 'context', text: l.slice(1), old: o++, new: n++ }), olds--, news--
        else if (mark === '-') hunk.lines.push({ type: 'delete', text: l.slice(1), old: o++, new: null }), olds--
        else if (mark === '+') hunk.lines.push({ type: 'insert', text: l.slice(1), old: null, new: n++ }), news--
        else return null
        if (olds < 0 || news < 0) return null
      }
      if (lines[i + 1]?.startsWith('\\')) i++
      f.hunks.push(hunk)
    }
    // Any other line is a head of the file's (index, similarity, rename): nothing drawn reads it.
  }
  return files
}
