// The spans of a Markdown source that are prose (inProse.ts), for the input box, which rewrites
// names in the source as typed. The parse is the renderer's (syntax.ts); its text nodes outside
// links, less the bare links in them (`bareLinks`, as the renderer finds them). A node the parse
// made with no place in the source (GFM's link literal splitting a text it decoded) has no span:
// the box cannot say where it is. The page's box imports it as it is, not when used: a message
// written while the service does not answer waits for no module.
import remarkParse from 'remark-parse'
import { unified } from 'unified'
import { bareLinks } from './links'
import { notProse } from './inProse'
import { SYNTAX } from './syntax'

interface Node {
  type: string
  children?: Node[]
  position?: { start: { offset?: number }; end: { offset?: number } }
}

export const parser = unified().use(remarkParse).use(SYNTAX)

/** The [start, end) offsets of the prose in `source`, in order. */
export function proseSpans(source: string): [number, number][] {
  const out: [number, number][] = []
  const walk = (n: Node) => {
    if (notProse(n.type)) return
    if (n.type === 'text') {
      const a = n.position?.start.offset
      const b = n.position?.end.offset
      if (a === undefined || b === undefined) return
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
  walk(parser.parse(source) as Node)
  return out
}
