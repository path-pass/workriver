// The messages a conversation's list holds, and where it stands both ways (page.md 21.2
// rule 4; chat.md 4). One rule puts every page in: the messages held and the page's are one
// list by id, in the conversation's order, by `pos`. A message given again is held once.
import type { ChatPage, Message, Names } from '../api/types'

/** The list's first index when it is made: the virtual list's indexes go down from it as older pages come above. */
const FIRST = 1_000_000_000

export interface Held {
  /** Oldest first. */
  items: Message[]
  /** Where the next older page starts; none when nothing older remains. */
  older?: string
  /** Where the list was read up to forward: catching up reads after it once nothing remains. */
  upto: string
  /** Where the next forward page starts while more remains (the last forward page's `newer`). */
  newer?: string
  /**
   * Whether the list has reached the newest (a page said no `newer`): from then on the reader
   * catches it up, even when a catching up stopped between two pages; until then (after a
   * jump) it goes on from its bottom.
   */
  end: boolean
  /** The virtual list's index of `items[0]`; it moves by what came above, so the rows stay where they are. */
  first: number
  /** What the ids in the held messages' texts name (page.md 3.4), every page's map in one; none for a reader who gets none. */
  names?: Names
}

/** A list made of one page: back from the newest, or around a message. */
export function start(p: ChatPage): Held {
  return { items: order([], p.messages), older: p.older, upto: p.upto, newer: p.newer, end: p.newer === undefined, first: FIRST, names: p.names }
}

/** Where the next forward read starts: the position the service gave for going on (`newer`) while more remains, else `upto`. */
export function forward(h: Held): string {
  return h.newer ?? h.upto
}

/** An older page, read back from `h.older`, above the list. */
export function before(h: Held, p: ChatPage): Held {
  return { ...put(h, order(p.messages, h.items)), older: p.older, names: named(h, p) }
}

/** A forward page, read on from `h.upto`, below the list. */
export function after(h: Held, p: ChatPage): Held {
  return { ...put(h, order(h.items, p.messages)), upto: p.upto, newer: p.newer, end: h.end || p.newer === undefined, names: named(h, p) }
}

/** The names held and a page's, in one: the page's are read later, so they win. */
function named(h: Held, p: ChatPage): Names | undefined {
  return h.names === undefined && p.names === undefined ? undefined : { ...h.names, ...p.names }
}

/** The list with `items`, its first index moved so that the row that was first keeps its index. */
/** A delivery that may still change: not ended, or one that cannot be confirmed yet (section 9). */
export const open = (m: Message) => m.delivery !== undefined && (m.delivery.word === 'not_delivered' || m.delivery.word === 'in_progress' || m.delivery.word === 'cannot_be_confirmed')

/** The held messages with `now`'s deliveries (read again by id); the list's order and positions stay. */
export function restated(h: Held, now: readonly Message[]): Held {
  const by = new Map(now.map(m => [m.id, m]))
  let changed = false
  const items = h.items.map(m => {
    const n = by.get(m.id)
    if (n === undefined || JSON.stringify(n.delivery) === JSON.stringify(m.delivery)) return m
    changed = true
    return { ...m, delivery: n.delivery }
  })
  return changed ? { ...h, items } : h
}

function put(h: Held, items: Message[]): Held {
  const was = h.items[0]
  const at = was ? items.findIndex(x => x.id === was.id) : 0
  return { ...h, items, first: h.first - Math.max(at, 0) }
}

/** `a` then `b` as one list by id (a later copy of a message replaces an earlier one), in the conversation's order. */
function order(a: Message[], b: Message[]): Message[] {
  const last = new Map<string, number>()
  const all = [...a, ...b]
  all.forEach((x, k) => last.set(x.id, k))
  const one = all.filter((x, k) => last.get(x.id) === k)
  return one.sort((x, y) => x.pos - y.pos)
}
