// The spans of a Markdown source that are prose (inProse.ts), for the input box, which rewrites
// names in the source as typed. The parse is CommonMark's, the renderer's parser without GFM's
// extensions, which hold no prose of their own: GFM's literal links the renderer undoes into
// text and finds again by `bareLinks`, as here. Its text nodes outside links, less the bare links
// in them. Imported when used: the parser is the renderer's, loaded with it.
import { fromMarkdown } from 'mdast-util-from-markdown'
import { bareLinks } from './links'
import { notProse } from './inProse'

interface Node {
  type: string
  children?: Node[]
  position?: { start: { offset?: number }; end: { offset?: number } }
}

/** The [start, end) offsets of the prose in `source`, in order. */
export function proseSpans(source: string): [number, number][] {
  const out: [number, number][] = []
  const walk = (n: Node) => {
    if (notProse(n.type)) return
    if (n.type === 'text') {
      // The parser places every node it makes.
      const [a, b] = [n.position!.start.offset!, n.position!.end.offset!]
      let at = a
      for (const l of bareLinks(source.slice(a, b))) {
        if (a + l.start > at) out.push([at, a + l.start])
        at = a + l.end
      }
      if (at < b) out.push([at, b])
      return
    }
    n.children?.forEach(walk)
  }
  walk(fromMarkdown(source) as Node)
  return out
}
