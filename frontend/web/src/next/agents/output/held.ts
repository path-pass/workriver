// Output from all starts, oldest first (page.md 5.3 and 21.2 rule 4).
import type { OutputItem, OutputPage } from '../../api/wire'

export interface Held {
  /** Oldest first, one per file, start and row. */
  items: OutputItem[]
  /** Where the next older page starts; none when nothing older remains. */
  older?: string
  /** Where the list was read up to forward. */
  upto: string
  /** Where the next forward page starts while more remains. */
  newer?: string
  /** The end of the output, updated only by forward reads, never by a late older page. */
  stopped?: string
  /** Which list this is: a list made anew is another. */
  made: number
}

/** Lists made so far: each list made is told apart from the one before by its count. */
let lists = 0

/** A list of one page: the last rows. */
export function start(p: OutputPage): Held {
  return { items: order([], p.items), older: p.older, upto: p.upto, newer: p.newer, stopped: p.stopped, made: ++lists }
}

/** Where the next forward read starts: `newer` while more remains, else `upto`. */
export function forward(h: Held): string {
  return h.newer ?? h.upto
}

/** An older page, read back from `h.older`: may overlap a late arrival. */
export function before(h: Held, p: OutputPage): Held {
  return { ...h, items: order(p.items, h.items), older: p.older }
}

/** A forward page, read on from `forward(h)`: may fill a gap between starts. */
export function after(h: Held, p: OutputPage): Held {
  // Rows above an unread gap belong to a later read back from older.
  const top = h.older === undefined ? undefined : h.items[0]
  const items = top ? p.items.filter(r => inOrder(top, r) <= 0) : p.items
  return { ...h, items: order(h.items, items), upto: p.upto, newer: p.newer, stopped: p.stopped }
}

export const rowKey = (r: OutputItem) => `${r.file}/${r.generation}/${r.seq}`

function inOrder(x: OutputItem, y: OutputItem): number {
  // Only a single-file raw page can have an unreadable start number.
  if (x.generation === undefined || y.generation === undefined) return x.seq - y.seq
  return x.generation - y.generation || x.seq - y.seq
}

function order(a: OutputItem[], b: OutputItem[]): OutputItem[] {
  const by = new Map<string, OutputItem>()
  for (const x of [...a, ...b]) by.set(rowKey(x), x)
  return [...by.values()].sort(inOrder)
}
