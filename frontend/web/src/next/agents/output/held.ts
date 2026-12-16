// The rows an output view holds, and where it stands both ways (page.md 21.2 rule 4, 5.3): one
// file's rows by `seq`, oldest first. A page of another file (`file_changed`: the agent's file
// was made again) replaces what is held: the old rows are no longer the file's.
import type { OutputItem, OutputPage } from '../../api/wire'

export interface Held {
  /** Oldest first, one per `seq`. */
  items: OutputItem[]
  /** Where the next older page starts; none when nothing older remains. */
  older?: string
  /** Where the list was read up to forward. */
  upto: string
  /** Where the next forward page starts while more remains. */
  newer?: string
  /** The end of the output, updated only by forward reads, never by a late older page. */
  stopped?: string
  /** Which list this is: a list made anew (its first page, or another file's) is another. */
  made: number
}

/** Lists made so far: each list made is told apart from the one before by its count. */
let lists = 0

/** A list of one page: the last rows, or a page of another file. */
export function start(p: OutputPage): Held {
  return { items: order([], p.items), older: p.older, upto: p.upto, newer: p.newer, stopped: p.stopped, made: ++lists }
}

/** Where the next forward read starts: `newer` while more remains, else `upto`. */
export function forward(h: Held): string {
  return h.newer ?? h.upto
}

/** An older page, read back from `h.older`: above the list, or, of another file, a new list. */
export function before(h: Held, p: OutputPage): Held {
  if (p.file_changed) return start(p)
  return { ...h, items: order(p.items, h.items), older: p.older }
}

/** A forward page, read on from `forward(h)`: below the list, or, of another file, a new list. */
export function after(h: Held, p: OutputPage): Held {
  if (p.file_changed) return start(p)
  return { ...h, items: order(h.items, p.items), upto: p.upto, newer: p.newer, stopped: p.stopped }
}

/** `a` then `b` as one list by `seq` (a later copy of a row replaces an earlier one), in order. */
function order(a: OutputItem[], b: OutputItem[]): OutputItem[] {
  const by = new Map<number, OutputItem>()
  for (const x of [...a, ...b]) by.set(x.seq, x)
  return [...by.values()].sort((x, y) => x.seq - y.seq)
}
