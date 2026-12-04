// Rule 4 (page.md 21.2): a read that pages is one snapshot with a position, and its reader
// goes on, one request in flight, until an answer says it reached the end: never "once". It
// starts no request once its view closed or the tab hid (live.ts `Life`): it stops, and the
// view reads again from the start when it is shown.
import { going, type Life } from './live'

/** A page as the API answers a list: its rows, and the position to go on from (none at the end). */
export interface Page<T> {
  items: T[]
  next?: string
}

/** Every row of a list, page after page, one request at a time, until a page has no `next`. */
export async function toTheEnd<T>(read: (after?: string) => Promise<Page<T>>, life: Life): Promise<T[]> {
  const all: T[] = []
  let after: string | undefined
  for (;;) {
    if (after !== undefined) going(life)
    const page = await read(after)
    all.push(...page.items)
    if (!page.next) return all
    after = page.next
  }
}

/** A path with its query, leaving out the values that are not there. */
export function withQuery(path: string, q: Record<string, string | undefined>): string {
  const s = new URLSearchParams()
  for (const [k, v] of Object.entries(q)) if (v !== undefined) s.set(k, v)
  const text = s.toString()
  return text ? `${path}?${text}` : path
}
