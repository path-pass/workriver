// What the conversation's list keeps and what it reads (page.md 7.1), by one distance: the zone,
// the view and one view's height on each side of it. The holder tells the zone in rows: the
// first and last row that meet it, or -1 and the number of rows where it reaches past the
// list's top or bottom edge. The list keeps the pages of the rows in the zone, and reads at an
// end only when the zone reaches past that end. So a page read at an end lies partly in the zone
// when it comes (the zone reached past the edge it is put at) and is kept; a page is dropped
// only when it lies wholly outside the zone, where nothing reads it again; whatever the size of
// a page, from one message that came to fifty read back.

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

/** `pages`: the rows in each page held, oldest first; `rows`: the rows drawn, those past the pages (the user's own, not written yet) the last page's. */
export function windowOf(pages: readonly number[], rows: number, zone: Zone): Window {
  const page = (row: number) => {
    let k = 0
    for (let left = row; k < pages.length - 1 && left >= pages[k]!; k++) left -= pages[k]!
    return k
  }
  return {
    from: page(Math.max(zone.first, 0)),
    to: page(Math.min(zone.last, rows - 1)),
    older: zone.first < 0,
    onward: zone.last >= rows,
  }
}
