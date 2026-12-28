// What the conversation's list keeps and what it reads (page.md 7.1), by one distance: the zone,
// the view and one view's height on each side of it. The holder tells the zone in rows: the
// first and last row that meet it, or -1 and the number of rows where it reaches past the
// list's top or bottom edge. The list keeps the pages of the rows in the zone and one page more
// below them, and reads at an end when the zone reaches past that end. A list that does not reach
// the newest also asks early for the page after its last, once the zone meets that last page.
// So a page read at an end lies partly in the zone when it comes (the zone reached past the edge
// it is put at), or is the page below it, and is kept; a page is dropped only when it lies wholly
// outside the zone and is not that page, where nothing reads it again; whatever the size of a
// page, from one message that came to fifty read back.
//
// Why the page below the zone: a page dropped above moves the rows up, and WebKit, where that
// shortens the scroll range below the view, clamps the view to its end instead of keeping its
// rows in place; with a page held below the zone the range stays long enough for the browser to
// keep them (the manager's decision, a page over the bound while the reader goes down). And a list
// at the newest does not drop its newest page as soon as it leaves the zone, to read it again.
// The early read is only asked for: nothing waits for it. Where it has not come, or the newest is
// near, too little can be left below the view: one page above stays until there is enough (`dropFrom`).

/** The rows that meet the zone; -1 and the number of rows where it reaches past the list's ends. */
export interface Zone {
  first: number
  last: number
}

export interface Window {
  /** The pages kept, by index in the pages held. */
  from: number
  to: number
  /** Whether to read a page above the list, and one below it. */
  older: boolean
  onward: boolean
}

/** The page of a drawn row. Pending drafts beyond the pages belong to the last one. */
export function pageOf(pages: readonly number[], row: number) {
  let k = 0
  for (; k < pages.length - 1 && row >= pages[k]!; k++) row -= pages[k]!
  return k
}

/**
 * `pages`: the rows in each page held, oldest first; `rows`: the rows drawn, those past the pages
 * (the user's own, not written yet) the last page's; `reaches`: whether the pages reach the newest.
 */
export function windowOf(pages: readonly number[], rows: number, zone: Zone, reaches = true): Window {
  const last = pages.length - 1
  const to = pageOf(pages, Math.min(zone.last, rows - 1))
  // An entirely filtered page still carries the position for the next read. Keep
  // those at the edge being read through and look past them for the page below.
  let below = to + 1
  while (below <= last && pages[below] === 0) below++
  return {
    from: zone.first < 0 ? 0 : pageOf(pages, zone.first),
    to: Math.min(below, last),
    older: zone.first < 0,
    onward: zone.last >= rows || (!reaches && below > last),
  }
}

/**
 * The first page to keep where `from` to `to` are the pages to keep: `from`, or the one above it where
 * less would be left below the view than what goes is high, for WebKit then moves the view. At the very
 * bottom it moves nothing. Only one is held back, so the rows held are bounded whatever a page is high.
 * `tops`: where each page starts, and where the last ends.
 */
export function dropFrom(tops: readonly number[], from: number, to: number, viewBottom: number): number {
  const below = tops[to + 1]! - viewBottom
  return from > 0 && below >= 1 && tops[from]! - tops[0]! > below ? from - 1 : from
}
