// What "add to message" and "copy" give for picked lines and for a file (page.md 7.1's table):
// plain Markdown text, one line naming the file and its lines, then a fenced block of the lines.
// It is the user's text from then on: nothing links it back to the code.
import type { Row } from './rows'

export type LineRow = Extract<Row, { kind: 'line' }>

/** The longest run of backticks in `s`. */
function longestTicks(s: string): number {
  let most = 0
  for (const m of s.matchAll(/`+/g)) most = Math.max(most, m[0].length)
  return most
}

/**
 * `path` as a code span, so a path's own Markdown characters stay as they are. A span cannot
 * cross a blank line, so a line break of a name (an agent's text) is written as its symbol, as
 * `visible` writes the other controls: the span is one line, and nothing of the name is Markdown.
 */
export function pathText(name: string): string {
  const path = name.replaceAll('\n', '\u240A').replaceAll('\r', '\u240D')
  const ticks = '`'.repeat(longestTicks(path) + 1)
  // A span that starts or ends with a backtick needs a space inside its ticks.
  const pad = path.startsWith('`') || path.endsWith('`') ? ' ' : ''
  return `${ticks}${pad}${path}${pad}${ticks}`
}

/** A file's language for a fenced block: its extension, when it has one a fence can carry. */
export function language(path: string): string {
  const name = path.slice(path.lastIndexOf('/') + 1)
  const dot = name.lastIndexOf('.')
  const ext = dot > 0 ? name.slice(dot + 1).toLowerCase() : ''
  return /^[\w+-]+$/.test(ext) ? ext : ''
}

const range = (ns: number[]) => (ns.length === 0 ? '' : ns[0] === ns[ns.length - 1] ? `L${ns[0]}` : `L${ns[0]}-${ns[ns.length - 1]}`)

/**
 * The text of `lines` (picked rows of the file at `path`, in order). Context and added lines
 * alone: named by their numbers now, the block's language the file's extension. With a removed
 * line the block is a diff that keeps each line's mark, the only way its text stays true; it
 * is named by the numbers now, or by the numbers before (and `removed`, the word for it) when
 * every line picked was removed.
 */
export function linesText(path: string, lines: readonly LineRow[], removed: string): string {
  const withRemoved = lines.some(l => l.type === 'delete')
  const onlyRemoved = lines.every(l => l.type === 'delete')
  const named = onlyRemoved ? `${range(lines.map(l => l.old!))} (${removed})` : range(lines.filter(l => l.new !== null).map(l => l.new!))
  const MARK = { insert: '+', delete: '-', context: ' ' } as const
  const body = lines.map(l => (withRemoved ? MARK[l.type] + l.text : l.text)).join('\n')
  const fence = '`'.repeat(Math.max(3, longestTicks(body) + 1))
  return `${pathText(path)} ${named}\n${fence}${withRemoved ? 'diff' : language(path)}\n${body}\n${fence}`
}
