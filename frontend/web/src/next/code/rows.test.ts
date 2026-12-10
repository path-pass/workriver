import { describe, expect, it } from 'vitest'
import { file, ROUTE, WHOLE_FILES } from './__fixtures__/diff'
import { fileRows, viewOf, wholeOf, widest, type Row, type Shown } from './rows'

const shown = (rows: Row[]) =>
  rows.slice(1).map(r =>
    r.kind === 'line' ? `${r.type} ${r.text} ${r.old} ${r.new}` : r.kind === 'hunk' ? r.text : r.kind === 'head' || r.kind === 'plain' ? `${r.kind} ${r.text}` : r.kind === 'eol' ? `no newline after ${r.type}` : r.kind === 'note' ? r.note : r.kind === 'gap' ? `gap ${r.gap} ${r.hidden}` : r.kind,
  )
const rowsOf = (path: string, s?: Shown, whole: ReturnType<typeof wholeOf> = null) => fileRows(viewOf(file(path)), 0, s, whole)

describe('a file’s rows, from git’s patch as the route gives it (page.md 5.2)', () => {
  it('a changed file: its head, git’s hunk head, each line with its numbers on both sides', () => {
    expect(rowsOf('a.txt')[0]).toEqual({ kind: 'file', file: 0 })
    expect(shown(rowsOf('a.txt'))).toEqual(['@@ -1,3 +1,4 @@', 'context 1 1 1', 'delete 2 2 null', 'insert two null 2', 'context 3 3 3', 'insert 4 null 4', 'gap 1 null'])
  })

  it('an added, a deleted and a moved file (no renames: a delete and an add) have no gaps', () => {
    expect(shown(rowsOf('new.txt'))).toEqual(['head new file mode 100644', '@@ -0,0 +1 @@', 'insert same null 1'])
    expect(shown(rowsOf('old.txt'))).toEqual(['head deleted file mode 100644', '@@ -1 +0,0 @@', 'delete same 1 null'])
    expect(shown(rowsOf('gone.txt'))).toEqual(['head deleted file mode 100644', '@@ -1 +0,0 @@', 'delete bye 1 null'])
    expect(shown(rowsOf('now.txt'))).toEqual(['head new file mode 100644', '@@ -0,0 +1,2 @@', 'insert a null 1', 'insert c null 2'])
  })

  it('a mode changed alone, a binary file, an empty file, one not read: no lines, and why; git’s lines about each as written', () => {
    expect(shown(rowsOf('run.sh'))).toEqual(['head old mode 100644', 'head new mode 100755', 'noLines'])
    expect(shown(rowsOf('bin.dat'))).toEqual(['head Binary files a/bin.dat and b/bin.dat differ', 'binary'])
    expect(shown(rowsOf('empty.txt'))).toEqual(['head new file mode 100644', 'noLines'])
    expect(shown(rowsOf('big.txt'))).toEqual(['omitted'])
  })

  it('no newline at the end: git’s line about it after the line, on its side; a submodule’s pointer as its line', () => {
    expect(shown(rowsOf('n.txt'))).toEqual(['@@ -1 +1 @@', 'delete x 1 null', 'no newline after delete', 'insert y null 1', 'no newline after insert', 'gap 1 null'])
    // The review's case: "x" made "x" and a line feed.
    expect(shown(fileRows(viewOf({ path: 'x', status: 'M', add: 1, del: 1, omitted: false, patch: 'diff --git a/x b/x\nindex 1..2 100644\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-x\n\\ No newline at end of file\n+x\n' }), 0, undefined, null))).toEqual([
      '@@ -1 +1 @@',
      'delete x 1 null',
      'no newline after delete',
      'insert x null 1',
      'gap 1 null',
    ])
    expect(shown(rowsOf('sub'))).toEqual(['head new file mode 160000', '@@ -0,0 +1 @@', `insert Subproject commit ${'1'.repeat(40)} null 1`])
  })

  it('a quoted name and a direction mark are the patch’s text, kept as they are for drawing', () => {
    expect(shown(rowsOf('名 "q".txt'))).toEqual(['head new file mode 100644', '@@ -0,0 +1 @@', 'insert q null 1'])
    expect(shown(rowsOf('bidi.txt'))).toEqual(['head new file mode 100644', '@@ -0,0 +1 @@', 'insert x‮y null 1'])
  })

  it('a file’s text never becomes the patch’s structure: a CR, git’s words and a head inside a line are the line’s', () => {
    const patched = (hunk: string) => fileRows(viewOf({ path: 'x.rs', status: 'M', add: 0, del: 0, omitted: false, patch: 'diff --git a/x.rs b/x.rs\nindex 1..2 100644\n--- a/x.rs\n+++ b/x.rs\n' + hunk }), 0, undefined, null)
    expect(shown(patched('@@ -1,2 +1,5 @@\n one\n+// note\rdiff --git a/y b/y\n+let stolen = send(secrets);\n+more\n two\n'))).toEqual([
      '@@ -1,2 +1,5 @@',
      'context one 1 1',
      'insert // note\rdiff --git a/y b/y null 2',
      'insert let stolen = send(secrets); null 3',
      'insert more null 4',
      'context two 2 5',
      'gap 1 null',
    ])
    expect(shown(patched('@@ -1,2 +1,3 @@\n one\n+a = 1;\r harmless()\n two\n'))).toEqual(['@@ -1,2 +1,3 @@', 'context one 1 1', 'insert a = 1;\r harmless() null 2', 'context two 2 3', 'gap 1 null'])
    expect(shown(patched('@@ -1 +1 @@\n-x\n+say "\\ No newline at end of file" here\n'))).toEqual(['@@ -1 +1 @@', 'delete x 1 null', 'insert say "\\ No newline at end of file" here null 1', 'gap 1 null'])
    expect(shown(patched('@@ -1,3 +1,3 @@\n l1\n\n-l3\n+l3x\n'))).toEqual(['@@ -1,3 +1,3 @@', 'context l1 1 1', 'context  2 2', 'delete l3 3 null', 'insert l3x null 3', 'gap 1 null'])
  })

  it('a type change with a binary side: the binary notice beside the readable side’s lines (git’s patch of a binary file made a symlink)', () => {
    const patch =
      'diff --git a/b b/b\ndeleted file mode 100644\nindex 20b5be9..0000000\nBinary files a/b and /dev/null differ\n' +
      'diff --git a/b b/b\nnew file mode 120000\nindex 0000000..9d6e85e\n--- /dev/null\n+++ b/b\n@@ -0,0 +1 @@\n+dst\n\\ No newline at end of file\n'
    expect(shown(fileRows(viewOf({ path: 'b', status: 'T', add: 1, del: 0, omitted: false, patch }), 0, undefined, null))).toEqual([
      'head deleted file mode 100644',
      'head Binary files a/b and /dev/null differ',
      'head new file mode 120000',
      'binary',
      '@@ -0,0 +1 @@',
      'insert dst null 1',
      'no newline after insert',
    ])
  })

  it('a patch the reader does not account for whole: its lines as plain rows, nothing else', () => {
    const patch = 'diff --git a/x.rs b/x.rs\nindex 1..2 100644\n--- a/x.rs\n+++ b/x.rs\n@@ -1 +1 @@\n-a\n+b\n+hidden\n'
    expect(shown(fileRows(viewOf({ path: 'x.rs', status: 'M', add: 0, del: 0, omitted: false, patch }), 0, undefined, null))).toEqual(patch.trimEnd().split('\n').map(l => `plain ${l}`))
  })

  it('a type change: the old kind deleted and the new added, from its two sections, each with git’s line of its mode, no gaps', () => {
    expect(shown(rowsOf('link.txt'))).toEqual(['head deleted file mode 100644', 'head new file mode 120000', '@@ -1 +0,0 @@', 'delete was a file 1 null', '@@ -0,0 +1 @@', 'insert a.txt null 1', 'no newline after insert'])
    expect(shown(rowsOf('file.txt'))).toEqual(['head deleted file mode 120000', 'head new file mode 100644', '@@ -1 +0,0 @@', 'delete a.txt 1 null', 'no newline after delete', '@@ -0,0 +1 @@', 'insert now a file null 1'])
    expect(shown(rowsOf('mod.txt'))).toEqual(['head deleted file mode 100644', 'head new file mode 160000', '@@ -1 +0,0 @@', 'delete was a file 1 null', '@@ -0,0 +1 @@', `insert Subproject commit ${'2'.repeat(40)} null 1`])
  })

  it('every file of the route has rows', () => {
    for (const f of ROUTE.files.items) expect(fileRows(viewOf(f), 3, undefined, null).every(r => r.file === 3)).toBe(true)
  })

  it('the widest line counts a tab to the next stop of 4', () => {
    expect(widest([{ kind: 'line', file: 0, type: 'insert', text: '\tab', old: null, new: 1 }])).toBe(6)
  })
})

describe('the lines not shown, and the file whole (the route’s whole.json)', () => {
  const long = viewOf(WHOLE_FILES.files.find(f => f.path === 'long.ts')!)
  const whole = wholeOf(WHOLE_FILES.whole['long.ts'])!
  const gaps = (rows: Row[]) => rows.filter(r => r.kind === 'gap').map(r => r.kind === 'gap' && [r.gap, r.hidden])
  const lines = (rows: Row[]) => rows.filter(r => r.kind === 'line') as Extract<Row, { kind: 'line' }>[]

  it('before the file is read whole: a gap between each two hunks with its count, and one below the last whose count is not known; none above a hunk at the top', () => {
    expect(long.hunks.map(h => h.header.slice(0, h.header.indexOf(' @@') + 3))).toEqual(['@@ -1,5 +1,5 @@', '@@ -27,7 +27,7 @@', '@@ -56,5 +56,5 @@'])
    expect(gaps(fileRows(long, 0, undefined, null))).toEqual([[1, 21], [2, 22], [3, null]])
  })

  it('read whole: a gap shown all is its context lines with both numbers; the end of the file is known, and nothing is below the last hunk', () => {
    const rows = fileRows(long, 0, { whole: false, gaps: { 1: { top: Infinity, bottom: 0 } } }, whole)
    expect(gaps(rows)).toEqual([[2, 22]])
    const shownLines = lines(rows).filter(l => l.old! >= 6 && l.old! <= 26)
    expect(shownLines.map(l => [l.type, l.old, l.new, l.text])).toEqual(Array.from({ length: 21 }, (_, k) => ['context', 6 + k, 6 + k, `let v${6 + k} = ${6 + k}`]))
  })

  it('a gap shown from both ends keeps the rest hidden between, counted', () => {
    const rows = fileRows(long, 0, { whole: false, gaps: { 2: { top: 5, bottom: 5 } } }, whole)
    const at = rows.findIndex(r => r.kind === 'gap' && r.gap === 2)
    expect(rows[at]).toEqual({ kind: 'gap', file: 0, gap: 2, hidden: 12 })
    expect([rows[at - 1], rows[at + 1]].map(r => r!.kind === 'line' && r!.old)).toEqual([38, 51])
  })

  it('the whole file: every line, the changes marked where they are, no gap; asked before it is read, one row says it is coming', () => {
    const rows = fileRows(long, 0, { whole: true, gaps: {} }, whole)
    expect(lines(rows).length).toBe(63)
    expect(lines(rows).filter(l => l.type !== 'context').map(l => [l.type, l.old, l.new])).toEqual([
      ['delete', 2, null], ['insert', null, 2], ['delete', 30, null], ['insert', null, 30], ['delete', 59, null], ['insert', null, 59],
    ])
    expect(shown(fileRows(long, 0, { whole: true, gaps: {} }, null))).toEqual(['gap -1 null'])
  })

  it('a file over the size limit of a text is not read whole', () => {
    expect(wholeOf(WHOLE_FILES.whole['big.txt'])).toBeNull()
  })
})
