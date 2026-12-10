// What the input box makes of its text at sending (page.md 3.4 (b), 7.1): a name typed (`i14`,
// `i14#5`) turns into the full id it resolves to now in the project (a task into
// `<#task:ID>`, an intent into its bare id); an agent named in the text, by "@" or by its
// name, turns into `<@agent:ID>`, a reference only. A name that resolves to nothing stays
// text. Code (fenced or inline) is sent as written. And the limits of a post (14.2).
import { MOST_FILES, MOST_NAME_BYTES, MOST_POST_BYTES } from '../api/limits'
import type { Resolved } from '../api/types'

export interface Found {
  start: number
  end: number
  /** As written: `i14#5`, `@worker-3`, `worker-3`. */
  written: string
}

/** The spans of code in a Markdown text: fenced blocks (to their end, or the text's) and inline code. */
function codeSpans(text: string): [number, number][] {
  return [...text.matchAll(/^```[^\n]*\n[\s\S]*?(?:^```[^\n]*$|(?![\s\S]))|`[^`\n]+`/gm)].map(m => [m.index, m.index + m[0].length])
}

function outsideCode<T extends Found>(text: string, found: T[]): T[] {
  const code = codeSpans(text)
  return found.filter(f => !code.some(([a, b]) => f.start >= a && f.start < b))
}

/** The names typed in the text (`i14`, `i14#5`), outside code, in order. */
export function typedNames(text: string): Found[] {
  return outsideCode(
    text,
    [...text.matchAll(/(?<![\w#/@.-])i\d+(?:#\d+)?(?![\w#-])/g)].map(m => ({ start: m.index, end: m.index + m[0].length, written: m[0] })),
  )
}

const escape = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')

/** The agents named in the text, by "@" or by their name, outside code, in order. */
export function namedAgents(text: string, agents: readonly { id: string; name: string }[]): (Found & { id: string; name: string })[] {
  const found: (Found & { id: string; name: string })[] = []
  // A longer name first, so `worker-12` is not read as `worker-1`.
  for (const a of [...agents].sort((x, y) => y.name.length - x.name.length)) {
    for (const m of text.matchAll(new RegExp(`(?<![\\w-])@?${escape(a.name)}(?![\\w-])`, 'g'))) {
      const start = m.index
      if (!found.some(f => start < f.end && f.start < start + m[0].length)) found.push({ start, end: start + m[0].length, written: m[0], id: a.id, name: a.name })
    }
  }
  return outsideCode(text, found).sort((x, y) => x.start - y.start)
}

/** The text as sent: each name resolved replaced by its id, each agent named by its reference. */
export function outgoing(text: string, resolved: ReadonlyMap<string, Resolved>, agents: readonly { id: string; name: string }[]): string {
  const swaps: { start: number; end: number; to: string }[] = []
  for (const f of typedNames(text)) {
    const r = resolved.get(f.written)
    if (r && r.kind !== 'not_here') swaps.push({ ...f, to: r.kind === 'task' ? `<#task:${r.id}>` : r.id })
  }
  for (const a of namedAgents(text, agents)) if (!swaps.some(s => a.start < s.end && s.start < a.end)) swaps.push({ ...a, to: `<@agent:${a.id}>` })
  let out = text
  for (const s of swaps.sort((x, y) => y.start - x.start)) out = out.slice(0, s.start) + s.to + out.slice(s.end)
  return out
}

/** Why a post cannot be sent as it is, or null (14.2; the service checks again). */
export type Problem = { kind: 'noText' } | { kind: 'tooMany'; most: number } | { kind: 'longName'; name: string; most: number } | { kind: 'tooLarge'; most: number }

export function problem(text: string, files: readonly File[]): Problem | null {
  if (text.trim() === '') return { kind: 'noText' }
  if (files.length > MOST_FILES) return { kind: 'tooMany', most: MOST_FILES }
  const long = files.find(f => new TextEncoder().encode(f.name).length > MOST_NAME_BYTES)
  if (long) return { kind: 'longName', name: long.name, most: MOST_NAME_BYTES }
  if (files.reduce((n, f) => n + f.size, new TextEncoder().encode(text).length) > MOST_POST_BYTES) return { kind: 'tooLarge', most: MOST_POST_BYTES }
  return null
}
