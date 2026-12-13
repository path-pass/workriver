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
// The early read is only asked for: nothing waits for it, and a page above may be dropped
// before it has come.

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

/**
 * `pages`: the rows in each page held, oldest first; `rows`: the rows drawn, those past the pages
 * (the user's own, not written yet) the last page's; `reaches`: whether the pages reach the newest.
 */
export function windowOf(pages: readonly number[], rows: number, zone: Zone, reaches = true): Window {
  const page = (row: number) => {
    let k = 0
    for (let left = row; k < pages.length - 1 && left >= pages[k]!; k++) left -= pages[k]!
    return k
  }
  const last = pages.length - 1
  const to = page(Math.min(zone.last, rows - 1))
  return {
    from: page(Math.max(zone.first, 0)),
    to: Math.min(to + 1, last),
    older: zone.first < 0,
    onward: zone.last >= rows || (!reaches && to === last),
  }
}
