// What of a Markdown text is prose (page.md 3.4): the text of its parse outside links; code holds
// no text of the parse (a code node has a value, not text children). The renderer draws bare
// links, the old page's file paths (Markdown.tsx) and the chips of ids (next/chat/refs.tsx) in
// it, and the input
// box finds the names it resolves in it (proseSpans.ts): one definition.

/** Whether a node of the parse, and all under it, is not prose. */
export const notProse = (type: string) => type === 'link' || type === 'linkReference'
