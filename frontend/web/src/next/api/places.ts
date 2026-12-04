// What a notice of the change stream says, and whom it concerns (page.md 21.2, item 2; code.md
// 4.5): a notice names the kinds of records that changed and where, a bounded set of places
// or "everywhere". A place is a container, never the changed row: a project, or a project and
// an intent of it, or those and one conversation or agent in it.
//
// **A view reads again when a notice's kind concerns it and one of the notice's places
// contains the view's place or lies inside it.** Level one's place is everything; a project's
// page and level two, the project; an intent's views, the project and the intent; an
// agent's output or a conversation, those and the one.

/** The owners whose notices the stream carries. */
export type Kind = 'work' | 'merges' | 'agents' | 'chat' | 'deliveries' | 'projects'

/** A place as a notice names it. */
export interface Place {
  project: string
  intent?: string
  conversation?: string
  agent?: string
}

/** A notice: which kinds changed, and where. */
export interface Notice {
  kinds: string[]
  places: 'everywhere' | Place[]
}

/** A view's place: everything (level one), or a place as a notice names one. */
export type ViewPlace = 'everything' | Place

/** A place as a path from the outside in; a thing in a project but in none of its intents
 *  (a manager, the project channel) has an empty intent before it, so it is never inside an
 *  intent. */
function path(p: Place): string[] {
  const within = p.conversation !== undefined ? `c:${p.conversation}` : p.agent !== undefined ? `a:${p.agent}` : undefined
  if (within === undefined) return p.intent === undefined ? [p.project] : [p.project, p.intent]
  return [p.project, p.intent ?? '', within]
}

function prefix(a: string[], b: string[]): boolean {
  return a.length <= b.length && a.every((x, i) => x === b[i])
}

/** Whether `place` contains the view's place or lies inside it. */
export function touches(view: ViewPlace, place: Place): boolean {
  if (view === 'everything') return true
  const v = path(view)
  const p = path(place)
  return prefix(p, v) || prefix(v, p)
}

/** Whether a notice concerns a view of `kinds` at `place`. */
export function concerns(notice: Notice, kinds: readonly Kind[], place: ViewPlace): boolean {
  if (!notice.kinds.some(k => (kinds as readonly string[]).includes(k))) return false
  if (notice.places === 'everywhere') return true
  return notice.places.some(p => touches(place, p))
}

/** A notice as the stream sends it, or null for bytes that are none. */
export function parseNotice(data: string): Notice | null {
  try {
    const n = JSON.parse(data) as Partial<Notice>
    if (!Array.isArray(n.kinds)) return null
    if (n.places === 'everywhere') return { kinds: n.kinds, places: 'everywhere' }
    if (!Array.isArray(n.places)) return null
    return { kinds: n.kinds, places: n.places.filter(p => typeof p?.project === 'string') }
  } catch {
    return null
  }
}
