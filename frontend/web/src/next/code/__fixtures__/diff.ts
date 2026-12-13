// A line's diff as the service answers it. `route.json` is the route's own answer for every
// kind of change, written and checked by crates/workriver/tests/entry.rs
// (`every_kind_of_change_through_the_route`); the commits and the pages are shaped as that
// file's A5a tests assert them (`a_lines_diff_is_base_to_head_in_its_repository`,
// `one_commits_diff`, `the_diff_pages_by_file_in_one_snapshot`), and a commit as `wire::named`
// writes it.
import type { FilePatch, LineDiff } from '../../api/wire'
import route from './route.json'
import whole from './whole.json'

export const ROUTE = route as { paths: { path: string; status: string }[]; more_paths: number; files: { items: FilePatch[] } }

/** A file of the route's answer, by its path. */
export const file = (path: string): FilePatch => ROUTE.files.items.find(f => f.path === path)!

export const C2 = '2'.repeat(40)
export const C1 = '1'.repeat(40)
export const FORK = 'f'.repeat(40)
/** Where a reading is: the service names it on every page (opaque to the page). */
export const READING = 'reading-1'

export const COMMITS = [
  { hash: C2, subject: 'c2: b', author: 'someone', date: '2026-12-10T10:02:00+01:00', task: null },
  { hash: C1, subject: 'c1: a second line', author: 'someone', date: '2026-12-10T10:01:00+01:00', task: 'u1#3' },
]

/** The whole line in one page: every kind of change. */
export const WHOLE: LineDiff = { line: 'l1', from: FORK, to: C2, reading: READING, commits: COMMITS, more_commits: false, paths: ROUTE.paths, more_paths: ROUTE.more_paths, files: { items: ROUTE.files.items } }

/** The same, two files a page: the first page (with the commits and every path), then the one read on from it. */
export const FIRST: LineDiff = { ...WHOLE, files: { items: ROUTE.files.items.slice(0, 2), next: 'p1' } }
export const SECOND: LineDiff = { line: 'l1', from: FORK, to: C2, reading: READING, files: { items: ROUTE.files.items.slice(2) } }

/** One commit's (`?commit=`): its own files, the line's commits beside them. */
export const ONE: LineDiff = { ...WHOLE, commit: C1, paths: [{ path: 'a.txt', status: 'M' }], files: { items: [file('a.txt')] } }

/**
 * The route's answers for files shown whole (`whole.json`, written and checked by
 * crates/workriver/tests/entry.rs `whole_files_through_the_route`): the first page's files
 * (`files`) and each read whole (`whole`): `long.ts`, 60 lines changed at 2, 30 and 59;
 * `wide.txt`, 500 lines changed at 2 and 480 (a gap of 471); `latin.txt`, whose hunk is text
 * but not every line (never whole); `big.txt`, over the size limit of a text.
 */
export const WHOLE_FILES = whole as { files: FilePatch[]; whole: Record<'long.ts' | 'wide.txt' | 'latin.txt' | 'big.txt', FilePatch> }

/** Its first page, as the route gives one: the reading's position names it (opaque to the page). */
export const EXPANDING: LineDiff = {
  line: 'l2',
  from: FORK,
  to: C2,
  reading: 'a-reading',
  commits: [],
  paths: WHOLE_FILES.files.map(f => ({ path: f.path, status: f.status })),
  files: { items: WHOLE_FILES.files },
}
