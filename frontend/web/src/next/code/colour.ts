// The colours of a file's code (page.md 5.2): Lezer's parsers (@lezer/*, MIT) and, for TOML and
// shell, CodeMirror's stream modes (@codemirror/legacy-modes 6.5.5 with @codemirror/streamparser
// 6.0.0's StringStream, MIT), each loaded the first time a file of its extension is read. A
// text is parsed as one: a hunk's side alone (its colours may be wrong where the hunk starts
// inside a comment or a string), a file read whole as the whole file (right). Every token is a
// span with Lezer's class (`tok-keyword`, …; index.css colours them) around a text node.
// Bounded by sizes alone, no clock: a side over 128 KiB is not coloured, nor a line over 1,000
// characters.
import type { StreamParser, StringStream as Stream } from '@codemirror/streamparser'
import type { highlightCode } from '@lezer/highlight'
import { language } from './pick'
import { TAB, type Line } from './rows'

/** A Lezer parser, as far as it is used here: a text to its tree. */
type Parser = { parse: (text: string) => Parameters<typeof highlightCode>[1] }

/** A coloured stretch of a line: its characters from `from` to `to`, and its classes. */
export interface Span {
  from: number
  to: number
  cls: string
}

/** The colours of a text, line by line (the text split at "\n"). */
export type Colourer = (text: string) => Span[][]

export const MOST_TEXT = 128 * 1024
export const MOST_LINE = 1000

/** A Lezer parser's colourer: @lezer/highlight is loaded with the parser, never with the page. */
const lezer = async (parser: Promise<Parser>): Promise<Colourer> => {
  const [p, { classHighlighter, highlightCode }] = await Promise.all([parser, import('@lezer/highlight')])
  return text => {
    const lines: Span[][] = [[]]
    let at = 0
    const put = (t: string, cls: string) => {
      if (cls) lines[lines.length - 1]!.push({ from: at, to: at + t.length, cls })
      at += t.length
    }
    highlightCode(text, p.parse(text), classHighlighter, put, () => {
      lines.push([])
      at = 0
    })
    return lines
  }
}

/** A stream mode's styles as Lezer's classes (what CodeMirror maps them to); a style not here is not coloured. */
const STYLE: Record<string, string> = {
  keyword: 'tok-keyword',
  atom: 'tok-atom',
  number: 'tok-number',
  string: 'tok-string',
  'string-2': 'tok-string2',
  quote: 'tok-string',
  comment: 'tok-comment',
  def: 'tok-variableName tok-definition',
  variable: 'tok-variableName',
  'variable-2': 'tok-variableName2',
  builtin: 'tok-variableName2',
  property: 'tok-propertyName',
  attribute: 'tok-propertyName',
  meta: 'tok-meta',
  operator: 'tok-operator',
  bracket: 'tok-punctuation',
}

const stream =
  <S,>(mode: StreamParser<S>, StringStream: typeof Stream): Colourer =>
  text => {
    const state = mode.startState!(2)
    return text.split('\n').map(line => {
      const spans: Span[] = []
      if (line === '') mode.blankLine?.(state, 2)
      const s = new StringStream(line, TAB, 2)
      while (!s.eol()) {
        const style = mode.token(s, state)
        // A mode that does not move on is broken (CodeMirror stops on it too).
        if (s.pos === s.start) throw new Error(`the ${mode.name} mode did not advance`)
        const cls = style
          ?.split(' ')
          .map(n => STYLE[n])
          .filter(Boolean)
          .join(' ')
        if (cls) spans.push({ from: s.start, to: s.pos, cls })
        s.start = s.pos
      }
      return spans
    })
  }

const js = (dialect?: string) => () => lezer(import('@lezer/javascript').then(m => (dialect ? m.parser.configure({ dialect }) : m.parser)))
const shell = () => Promise.all([import('@codemirror/streamparser'), import('@codemirror/legacy-modes/mode/shell')]).then(([s, m]) => stream(m.shell, s.StringStream))

/** The colourer of each extension coloured, loaded when first asked. */
const BY_EXTENSION: Record<string, () => Promise<Colourer>> = {
  js: js(),
  mjs: js(),
  cjs: js(),
  jsx: js('jsx'),
  ts: js('ts'),
  mts: js('ts'),
  cts: js('ts'),
  tsx: js('ts jsx'),
  rs: () => lezer(import('@lezer/rust').then(m => m.parser)),
  json: () => lezer(import('@lezer/json').then(m => m.parser)),
  css: () => lezer(import('@lezer/css').then(m => m.parser)),
  html: () => lezer(import('@lezer/html').then(m => m.parser)),
  htm: () => lezer(import('@lezer/html').then(m => m.parser)),
  py: () => lezer(import('@lezer/python').then(m => m.parser)),
  go: () => lezer(import('@lezer/go').then(m => m.parser)),
  yaml: () => lezer(import('@lezer/yaml').then(m => m.parser)),
  yml: () => lezer(import('@lezer/yaml').then(m => m.parser)),
  md: () => lezer(import('@lezer/markdown').then(m => m.parser)),
  markdown: () => lezer(import('@lezer/markdown').then(m => m.parser)),
  toml: () => Promise.all([import('@codemirror/streamparser'), import('@codemirror/legacy-modes/mode/toml')]).then(([s, m]) => stream(m.toml, s.StringStream)),
  sh: shell,
  bash: shell,
  zsh: shell,
}

/** The extension a file at `path` is coloured by, or none. */
export const colouredBy = (path: string): string | null => {
  const ext = language(path)
  return ext in BY_EXTENSION ? ext : null
}

const loading = new Map<string, Promise<Colourer>>()
/** The colourer of `ext` (one that `colouredBy` gave), loaded once for the page. */
export function colourer(ext: string): Promise<Colourer> {
  let p = loading.get(ext)
  if (!p) loading.set(ext, (p = BY_EXTENSION[ext]!()))
  return p
}

/** A line's key among its file's: its numbers. */
export const numbers = (l: { old: number | null; new: number | null }) => `${l.old}:${l.new}`

/**
 * The colours of `lines` (a hunk's, or a file's read whole), by their numbers: the old side
 * (context and removed lines) and the new side (context and added lines) each parsed as one
 * text; a removed line takes the old side's, the others the new side's.
 */
export function colourLines(colour: Colourer, lines: readonly Line[], into = new Map<string, Span[]>()): Map<string, Span[]> {
  for (const side of ['old', 'new'] as const) {
    const mine = lines.filter(l => l[side] !== null)
    const text = mine.map(l => l.text).join('\n')
    if (text.length > MOST_TEXT) continue
    const spans = colour(text)
    mine.forEach((l, k) => {
      if ((side === 'old') === (l.type === 'delete') && l.text.length <= MOST_LINE) into.set(numbers(l), spans[k]!)
    })
  }
  return into
}

/** A line cut where its colours and its marked words change: each piece with its classes and whether it is marked. */
export function pieces(text: string, spans: readonly Span[] | undefined, marked: readonly { from: number; to: number }[]): { text: string; cls: string; marked: boolean }[] {
  const cuts = new Set([0, text.length])
  for (const s of spans ?? []) cuts.add(s.from).add(s.to)
  for (const m of marked) cuts.add(m.from).add(m.to)
  const at = [...cuts].sort((a, b) => a - b)
  const out: { text: string; cls: string; marked: boolean }[] = []
  for (let k = 0; k + 1 < at.length; k++) {
    const [from, to] = [at[k]!, at[k + 1]!]
    if (from === to) continue
    out.push({
      text: text.slice(from, to),
      cls: spans?.find(s => s.from <= from && s.to >= to)?.cls ?? '',
      marked: marked.some(m => m.from <= from && m.to >= to),
    })
  }
  return out
}
