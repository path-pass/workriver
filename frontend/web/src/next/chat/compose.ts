// What the input box makes of its text when it is sent (page.md 3.4 (b), 7.1): a name typed
// (`i14`, `i14#5`) turns into the full id it resolves to then in the project (a task into
// `<#task:ID>`, an intent into its bare id); an agent named in the text turns into
// `<@agent:ID>`, a reference only. A name that resolves to nothing stays text. Names are found
// in prose only, where the renderer draws chips (content/inProse.ts): never in code or a link.
// And the limits of a post (14.2).
import { proseSpans } from '@/content/proseSpans'
import { showsNothing } from '@/content/choice/surface'
import * as calls from '../api/calls'
import type { Post } from '../api/conversation'
import { MOST_FILES, MOST_NAME_BYTES, MOST_POST_BYTES } from '../api/limits'
import type { Resolution } from '../api/wire'
import { readAgents } from './agents'

/** What the service removes from a text when it is posted (workriver-chat's `clean`): what hides text or turns its order. */
export const clean = (text: string) => text.replace(/[\u061c\u180e\u200b\u200e\u200f\u202a-\u202e\u2060-\u2064\u2066-\u2069\ufeff\u{e0000}-\u{e007f}]/gu, '')

/** What is sent of a text that has to say something: nothing when none of it is seen, as the service counts it (`shows_nothing`). */
export const written = (text: string | undefined) => {
  const said = clean(text ?? '').trim()
  return showsNothing(said) ? '' : said
}

/** The question that names a card, for its heading as in a list (the service's `Asked::title`): the first whose title shows something, else the first. */
export const headingOf = <Q extends { title: string }>(questions: readonly Q[]) => questions.find(q => written(q.title) !== '') ?? questions[0]

export interface Found {
  start: number
  end: number
  /** As written: `i14#5`, `@worker-3`, `worker-3`. */
  written: string
}

/** The prose of a text: [start, end) offsets (content/proseSpans.ts). */
export type Prose = readonly (readonly [number, number])[]

/** The matches of `re` that lie wholly in the prose, in order. */
function inProse(text: string, prose: Prose, re: RegExp): Found[] {
  return [...text.matchAll(re)].map(m => ({ start: m.index, end: m.index + m[0].length, written: m[0] })).filter(f => prose.some(([a, b]) => a <= f.start && f.end <= b))
}

/** The names typed in the text's prose (`i14`, `i14#5`), in order. */
export function typedNames(text: string, prose: Prose): Found[] {
  return inProse(text, prose, /(?<![\w#/@.-])i\d+(?:#\d+)?(?![\w#-])/g)
}

const escape = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')

/** How an agent is named in the text (page.md 3.4 (b)): only by "@" and its name; a bare name is ordinary text. */
const naming = (name: string) => new RegExp(`(?<![\\w-])@${escape(name)}(?![\\w-])`, 'g')

/** The agents named in the text's prose, in order. */
export function namedAgents(text: string, prose: Prose, agents: readonly { id: string; name: string }[]): (Found & { id: string; name: string })[] {
  const found: (Found & { id: string; name: string })[] = []
  // A longer name first, so `worker-12` is not read as `worker-1`.
  for (const a of [...agents].sort((x, y) => y.name.length - x.name.length)) {
    for (const f of inProse(text, prose, naming(a.name))) if (!found.some(g => f.start < g.end && g.start < f.end)) found.push({ ...f, id: a.id, name: a.name })
  }
  return found.sort((x, y) => x.start - y.start)
}

/** The text as sent: each name resolved replaced by its id, each agent named by its reference. */
export function outgoing(text: string, prose: Prose, resolved: ReadonlyMap<string, Resolution>, agents: readonly { id: string; name: string }[]): string {
  const swaps: { start: number; end: number; to: string }[] = []
  for (const f of typedNames(text, prose)) {
    const r = resolved.get(f.written)
    if (r && r.kind !== 'not_here') swaps.push({ ...f, to: r.kind === 'task' ? `<#task:${r.id}>` : r.id })
  }
  for (const a of namedAgents(text, prose, agents)) if (!swaps.some(s => a.start < s.end && s.start < a.end)) swaps.push({ ...a, to: `<@agent:${a.id}>` })
  let out = text
  for (const s of swaps.sort((x, y) => y.start - x.start)) out = out.slice(0, s.start) + s.to + out.slice(s.end)
  return out
}

/** What the box knows as it hands its text over; the post is made from it when it is sent. */
export interface Handed extends Post {
  project: string
  /** The project's agents, as the box had them; undefined: it had not read them, the post reads them. */
  agents: readonly { id: string; name: string }[] | undefined
  /** The names the box has already resolved. */
  known: ReadonlyMap<string, Resolution>
}

/**
 * The post: its prose's names resolved now (those the box had not), its agents named by
 * reference (read now when the box had not read them). A read that fails fails the post: it is
 * not sent with its names as typed, and is made again when it is sent again (outbox.ts).
 */
export async function made(h: Handed): Promise<Post> {
  const prose = proseSpans(h.text)
  const missing = [...new Set(typedNames(h.text, prose).map(f => f.written))].filter(n => !h.known.has(n))
  const [got, agents] = await Promise.all([
    missing.length === 0 ? [] : calls.names(h.project, missing),
    // Only "@" names an agent: a text with none depends on no list.
    h.agents ?? (h.text.includes('@') ? readAgents(h.project, h.to.channel === 'intent' ? h.to.id : undefined).then(m => [...m.values()]) : []),
  ])
  const names = new Map([...h.known, ...got.map(g => [g.name, g] as const)])
  return { to: h.to, recipient: h.recipient, draft: h.draft, files: h.files, text: outgoing(h.text, prose, names, agents) }
}

/** Why a post cannot be sent as it is, or null (14.2; the service checks again). */
export type Problem = { kind: 'noText' } | Over

/** What of a post is over its limits; a gate's answer has the same. */
export type Over = { kind: 'tooMany'; most: number } | { kind: 'longName'; name: string; most: number } | { kind: 'tooLarge'; most: number }

export function problem(text: string, files: readonly File[]): Problem | null {
  return written(text) === '' ? { kind: 'noText' } : tooMuch(text, files)
}

export function tooMuch(text: string, files: readonly File[]): Over | null {
  if (files.length > MOST_FILES) return { kind: 'tooMany', most: MOST_FILES }
  const long = files.find(f => new TextEncoder().encode(f.name).length > MOST_NAME_BYTES)
  if (long) return { kind: 'longName', name: long.name, most: MOST_NAME_BYTES }
  if (files.reduce((n, f) => n + f.size, new TextEncoder().encode(text).length) > MOST_POST_BYTES) return { kind: 'tooLarge', most: MOST_POST_BYTES }
  return null
}
