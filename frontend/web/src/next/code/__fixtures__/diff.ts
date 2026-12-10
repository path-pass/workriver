// A line's diff as the service answers it, shaped as crates/workriver/tests/entry.rs's A5a tests
// assert it (`a_lines_diff_is_base_to_head_in_its_repository`, `one_commits_diff`,
// `the_diff_pages_by_file_in_one_snapshot`) and as `wire::file_change` and `wire::named` write a
// file and a commit: a.txt changed ("1\n" to "1\n2\n"), b.txt added, two commits newest first,
// the second with a `Task:` trailer.
import type { FileChange, LineDiff } from '../../api/types'

export const C2 = '2'.repeat(40)
export const C1 = '1'.repeat(40)
export const FORK = 'f'.repeat(40)

export const A_TXT: FileChange = { path: 'a.txt', status: 'M', add: 1, del: 0, before: '1\n', after: '1\n2\n', omitted: false }
export const B_TXT: FileChange = { path: 'b.txt', status: 'A', add: 1, del: 0, after: 'b\n', omitted: false }

export const COMMITS = [
  { hash: C2, subject: 'c2: b', author: 'someone', date: '2026-12-10T10:02:00+01:00', task: null },
  { hash: C1, subject: 'c1: a second line', author: 'someone', date: '2026-12-10T10:01:00+01:00', task: 'u1#3' },
]
export const PATHS = [
  { path: 'a.txt', status: 'M' },
  { path: 'b.txt', status: 'A' },
]

/** The whole line in one page. */
export const WHOLE: LineDiff = { line: 'l1', from: FORK, to: C2, commits: COMMITS, more_commits: false, paths: PATHS, files: { items: [A_TXT, B_TXT] } }

/** The whole line a file a page (`?limit=1`): the first page, then the one read on from it. */
export const FIRST: LineDiff = { ...WHOLE, files: { items: [A_TXT], next: 'p1' } }
export const SECOND: LineDiff = { line: 'l1', from: FORK, to: C2, files: { items: [B_TXT] } }

/** One commit's (`?commit=`): its own files, the line's commits beside them. */
export const ONE: LineDiff = { ...WHOLE, commit: C1, paths: [{ path: 'a.txt', status: 'M' }], files: { items: [A_TXT] } }

/** A binary side and one over the size limit, as `wire::file_change` writes them: no texts, no counts. */
export const BINARY: FileChange = { path: 'img.png', status: 'M', add: 0, del: 0, before_binary: true, after_binary: true, omitted: false }
export const OMITTED: FileChange = { path: 'big.json', status: 'M', add: 0, del: 0, omitted: true }
