// Rule 4 (page.md 21.2): a read that pages is one snapshot with a position, and its reader
// goes on, one request in flight, until an answer says it reached the end: never "once".

/** A page as the API answers a list: its rows, and the position to go on from (none at the end). */
export interface Page<T> {
  items: T[]
  next?: string
}

/** Every row of a list, page after page, one request at a time, until a page has no `next`. */
export async function toTheEnd<T>(read: (after?: string) => Promise<Page<T>>): Promise<T[]> {
  const all: T[] = []
  let after: string | undefined
  for (;;) {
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
