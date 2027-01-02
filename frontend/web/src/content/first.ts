// A topic's first sentence, drawn as its heading (page.md 7.1). The source is not cut: the end is
// looked for in the parse, in the first paragraph's own text (none in a link, code or emphasis),
// and the nodes up to it become a paragraph of their own, `md-first`.
import { parser } from './proseSpans'

interface Node {
  type: string
  value?: string
  children?: Node[]
  data?: { hProperties: { className: string } }
}

/** A stop with what closes after it; one of `.?!` counts before a space or at the end only. A run of them is tried once, from its start. */
const STOP = /[。？！][。？！.?!]*[”’」』）】》"')\]]*|(?<![.?!])[.?!]+[”’"')\]]*(?=\s|$)/g
/** Less is no heading ("e.g.", "好的！"): the search goes on. */
const LEAST = 12
/** A paragraph without a stop is the heading whole, up to this many characters. */
const MOST = 160

/** What it says; what has no words of its own here (a reference, an image) is taken for 12 columns. */
const words = (n: Node): string => n.value ?? (n.children?.length ? n.children.map(words).join('') : n.type === 'break' ? '\n' : ' '.repeat(LEAST))
/** Columns: a full-width character is two. */
const columns = (s: string) => [...s].reduce((sum, c) => sum + (c >= '\u2e80' ? 2 : 1), 0)
/** What parts two sentences, and is dropped between them. No other blank: a sign drawn as its mark (visible.ts), a carriage return too, is a word. */
const SPACE = /^[ \t\n]+/
const blank = (n?: Node) => n?.type === 'break' || (n?.type === 'text' && n.value!.replace(SPACE, '') === '')

/** A paragraph's nodes up to the end of its first sentence, and those after it; undefined: it has none. */
function cut(all: Node[]): [Node[], Node[]] | undefined {
  if (all[0]!.type === 'strong' && (!all[1] || all[1].type === 'break' || all[1].value?.startsWith('\n'))) return [all.slice(0, 1), all.slice(1)]
  let before = ''
  for (const [k, n] of all.entries()) {
    const text = n.type === 'text' ? n.value! : ''
    for (const m of text.matchAll(STOP)) {
      const end = m.index + m[0].length
      // At the end of this text, with more of the sentence right after it (a link, code): no end.
      if (end === text.length && /^[.?!]/.test(m[0]) && all[k + 1] && all[k + 1]!.type !== 'break') continue
      if (columns(before + text.slice(0, end)) < LEAST) continue
      return [[...all.slice(0, k), { type: 'text', value: text.slice(0, end) }], [{ type: 'text', value: text.slice(end) }, ...all.slice(k + 1)]]
    }
    before += words(n)
  }
  return [...before].length <= MOST ? [all, []] : undefined
}

/** A remark plugin, the last: a heading, a wholly bold line or a first sentence at the start is `md-first`. */
export function firstSentence() {
  const data = { hProperties: { className: 'md-first' } }
  return (tree: unknown) => {
    const blocks = (tree as Node).children!
    const block = blocks[0]
    if (block?.type === 'heading') block.data = data
    if (block?.type !== 'paragraph') return
    const [first, rest] = cut(block.children!) ?? []
    if (!first || !rest) return
    while (blank(rest[0])) rest.shift()
    if (rest[0]?.type === 'text') rest[0].value = rest[0].value!.replace(SPACE, '')
    blocks.splice(0, 1, { type: 'paragraph', children: first, data }, ...(rest.length > 0 ? [{ type: 'paragraph', children: rest }] : []))
  }
}

/** A text's heading as text, for a place that draws no Markdown; without one, its first line with something in it. */
export const headingText = (source: string): string => lead(parser.parse(source) as Node)

function lead(n: Node): string {
  const block = n.type === 'heading' || n.type === 'paragraph'
  if (!block && n.children) return n.children.reduce((said, c) => said || lead(c), '')
  const text = block ? ((n.type === 'paragraph' && cut(n.children!)?.[0]) || n.children!).map(words).join('').trim() : (n.value ?? '').trim().split('\n')[0]!
  return [...text].length > MOST ? `${[...text].slice(0, MOST).join('')}…` : text
}
