import { parse } from 'diff2html'
import { describe, expect, it } from 'vitest'
import { file, ROUTE } from './__fixtures__/diff'
import { fileRows, rowsOf, widest, type Row } from './rows'

const shown = (rows: Row[]) =>
  rows.slice(1).map(r => (r.kind === 'line' ? `${r.type} ${r.text} ${r.old} ${r.new}` : r.kind === 'hunk' ? r.text : r.kind === 'mode' ? `mode ${r.from} ${r.to}` : r.kind === 'note' ? r.note : r.kind))

describe('a file’s rows, from git’s patch as the route gives it (page.md 5.2)', () => {
  it('a changed file: its head, git’s hunk head, each line with its numbers on both sides', () => {
    expect(fileRows(file('a.txt'), 0, parse)[0]).toEqual({ kind: 'file', file: 0 })
    expect(shown(fileRows(file('a.txt'), 0, parse))).toEqual(['@@ -1,3 +1,4 @@', 'context 1 1 1', 'delete 2 2 null', 'insert two null 2', 'context 3 3 3', 'insert 4 null 4'])
  })

  it('an added, a deleted and a moved file (no renames: a delete and an add)', () => {
    expect(shown(fileRows(file('new.txt'), 0, parse))).toEqual(['@@ -0,0 +1 @@', 'insert same null 1'])
    expect(shown(fileRows(file('old.txt'), 0, parse))).toEqual(['@@ -1 +0,0 @@', 'delete same 1 null'])
    expect(shown(fileRows(file('gone.txt'), 0, parse))).toEqual(['@@ -1 +0,0 @@', 'delete bye 1 null'])
    expect(shown(fileRows(file('now.txt'), 0, parse))).toEqual(['@@ -0,0 +1,2 @@', 'insert a null 1', 'insert c null 2'])
  })

  it('a mode changed alone, a binary file, an empty file, one not read: no lines, and why', () => {
    expect(shown(fileRows(file('run.sh'), 0, parse))).toEqual(['mode 100644 100755', 'noLines'])
    expect(shown(fileRows(file('bin.dat'), 0, parse))).toEqual(['binary'])
    expect(shown(fileRows(file('empty.txt'), 0, parse))).toEqual(['noLines'])
    expect(shown(fileRows(file('big.txt'), 0, parse))).toEqual(['omitted'])
  })

  it('no newline at the end: the lines, without git’s line about it; a submodule’s pointer as its line', () => {
    expect(shown(fileRows(file('n.txt'), 0, parse))).toEqual(['@@ -1 +1 @@', 'delete x 1 null', 'insert y null 1'])
    expect(shown(fileRows(file('sub'), 0, parse))).toEqual(['@@ -0,0 +1 @@', `insert Subproject commit ${'1'.repeat(40)} null 1`])
  })

  it('a quoted name and a direction mark are the patch’s text, kept as they are for drawing', () => {
    expect(shown(fileRows(file('名 "q".txt'), 0, parse))).toEqual(['@@ -0,0 +1 @@', 'insert q null 1'])
    expect(shown(fileRows(file('bidi.txt'), 0, parse))).toEqual(['@@ -0,0 +1 @@', 'insert x‮y null 1'])
  })

  it('a page’s files are numbered on from the files read before it; every file of the route is drawn', () => {
    const rows = rowsOf(ROUTE.files.items.slice(1), 1, parse)
    expect(new Set(rows.map(r => r.file))).toEqual(new Set(ROUTE.files.items.slice(1).map((_, k) => k + 1)))
  })

  it('the widest line counts a tab to the next stop of 4', () => {
    expect(widest([{ kind: 'line', file: 0, type: 'insert', text: '\tab', old: null, new: 1 }])).toBe(6)
  })
})
