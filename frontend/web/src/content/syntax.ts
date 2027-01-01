// The Markdown the page reads (page.md 3.4): CommonMark with GFM's extensions. One configuration,
// the renderer's (Markdown.tsx) and the input box's (proseSpans.ts), so both find the same
// text, links, code and footnotes in a source.
import remarkGfm from 'remark-gfm'

/** The remark plugins that make the parse: the renderer's first, and all of the box's. */
export const SYNTAX = [remarkGfm]
