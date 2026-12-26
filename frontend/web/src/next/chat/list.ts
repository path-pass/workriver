// The messages a conversation's list holds, and where it stands both ways (page.md 7.1, 21.2
// rule 4; chat.md 4). The list holds pages, each as the service gave it: its messages, and the
// positions it gave for going on from it, back (`older`) and forward (`newer` while more
// remains, else `upto`). The list's own positions are those of its first and last page, never
// worked out: so a page dropped (`keep`) is read again, on the way back to it, from the
// position its neighbour gave. One rule puts every page in: the messages held and the page's
// are one list by id, in the conversation's order, by `pos`; a message given again is held
// once, where the order puts it (in the later of the two pages), as the page read last gave
// it, whichever end that page was put at (a later reading by id replaces it whole: reads.ts).
import type { ChatPage, Message } from '../api/messages'
import type { Names } from '../api/wire'

/** A page as the service gave it, less the messages a later page gave again. */
export interface Page {
  /** Oldest first; never empty. */
  items: Message[]
  /** Where the page before it starts; none when nothing older remains. */
  older?: string
  /** Where the page after it starts: the page's `newer` while more remained, else its `upto`. */
  forward: string
  /** What the ids in its messages' texts name (page.md 3.4); none for a reader who gets none. */
  names?: Names
  /** When it was read, counted in the list: a page read later wins in the names. */
  read: number
}

export interface Held {
  /** Oldest first; never empty. */
  pages: Page[]
  /** Every page's messages, oldest first. */
  items: Message[]
  /**
   * Whether the list reaches the newest (a page said no `newer`, and no page below has been
   * dropped since): from then on the reader catches it up, even when a catching up stopped
   * between two pages; until then (after a jump, or a page dropped below) it goes on from its
   * bottom.
   */
  end: boolean
  /** Every held page's map in one, the one read later winning; none when no page has one. */
  names?: Names
}

/** A list made of one page: back from the newest, or around a message. */
export function start(p: ChatPage): Held {
  return held([page(p, 0)], p.newer === undefined)
}

/** Where the next older page starts; none when nothing older remains. */
export function older(h: Held): string | undefined {
  return h.pages[0]!.older
}

/** Where the next forward read starts: the position the list's last page gave for going on. */
export function forward(h: Held): string {
  return h.pages[h.pages.length - 1]!.forward
}

/** An older page, read back from `older(h)`, above the list. */
export function before(h: Held, p: ChatPage): Held {
  if (p.messages.length === 0) return held([{ ...h.pages[0]!, older: p.older }, ...h.pages.slice(1)], h.end)
  return held(put([page(p, next(h))], h.pages), h.end)
}

/** A forward page, read on from `forward(h)`, below the list. */
export function after(h: Held, p: ChatPage): Held {
  const end = h.end || p.newer === undefined
  if (p.messages.length === 0) {
    const last = h.pages[h.pages.length - 1]!
    return held([...h.pages.slice(0, -1), { ...last, forward: p.newer ?? p.upto }], end)
  }
  return held(put(h.pages, [page(p, next(h))]), end)
}

/** The pages `from` to `to` (indexes in `h.pages`) kept, the others dropped; a page dropped below means the list no longer reaches the newest. */
export function keep(h: Held, from: number, to: number): Held {
  if (from <= 0 && to >= h.pages.length - 1) return h
  return held(h.pages.slice(Math.max(from, 0), to + 1), h.end && to >= h.pages.length - 1)
}

/** Held messages read again by id: each replaced whole by `now`'s reading; the order and positions stay; nothing changed, the same list. */
export function reread(h: Held, now: readonly Message[]): Held {
  const by = new Map(now.map(m => [m.id, m]))
  let changed = false
  const pages = h.pages.map(p => {
    let mine = false
    const items = p.items.map(m => {
      const n = by.get(m.id)
      if (n === undefined || JSON.stringify(n) === JSON.stringify(m)) return m
      mine = true
      return n
    })
    changed ||= mine
    return mine ? { ...p, items } : p
  })
  return changed ? held(pages, h.end) : h
}

function page(p: ChatPage, read: number): Page {
  return { items: [...p.messages].sort((x, y) => x.pos - y.pos), older: p.older, forward: p.newer ?? p.upto, names: p.names, read }
}

function next(h: Held): number {
  return Math.max(...h.pages.map(p => p.read)) + 1
}

/**
 * `a` then `b`: a message in both is held in `b`'s page alone, as the page read last gave it; a
 * page left with none is dropped.
 */
function put(a: Page[], b: Page[]): Page[] {
  const again = new Set(b.flatMap(p => p.items.map(m => m.id)))
  const kept = a.map(p => (p.items.some(m => again.has(m.id)) ? { ...p, items: p.items.filter(m => !again.has(m.id)) } : p)).filter(p => p.items.length > 0)
  // The copy of each message given in both, from the page read last.
  const last = new Map<string, { m: Message; read: number }>()
  for (const p of [...a, ...b]) for (const m of p.items) if (again.has(m.id) && (last.get(m.id)?.read ?? -1) < p.read) last.set(m.id, { m, read: p.read })
  const now = b.map(p => (p.items.some(m => last.get(m.id)!.m !== m) ? { ...p, items: p.items.map(m => last.get(m.id)!.m) } : p))
  return [...kept, ...now]
}

function held(pages: Page[], end: boolean): Held {
  const maps = [...pages].sort((a, b) => a.read - b.read).flatMap(p => (p.names === undefined ? [] : [p.names]))
  return { pages, items: pages.flatMap(p => p.items), end, names: maps.length === 0 ? undefined : Object.assign({}, ...maps) }
}
