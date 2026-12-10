import { describe, expect, it } from 'vitest'
import { A_TXT, B_TXT, BINARY, OMITTED } from './__fixtures__/diff'
import { fileRows, MAX_EDIT, rowsOf, widest } from './rows'

describe('a file’s rows (page.md 5.2)', () => {
  it('a changed file: its head, a hunk’s head as git writes it, each line with its numbers on both sides', () => {
    expect(fileRows(A_TXT, 0)).toEqual([
      { kind: 'file', file: 0 },
      { kind: 'hunk', file: 0, text: '@@ -1,1 +1,2 @@' },
      { kind: 'line', file: 0, type: 'context', text: '1', old: 1, new: 1 },
      { kind: 'line', file: 0, type: 'insert', text: '2', old: null, new: 2 },
    ])
  })

  it('an added file starts its side before at 0, as git does', () => {
    expect(fileRows(B_TXT, 1)).toEqual([
      { kind: 'file', file: 1 },
      { kind: 'hunk', file: 1, text: '@@ -0,0 +1,1 @@' },
      { kind: 'line', file: 1, type: 'insert', text: 'b', old: null, new: 1 },
    ])
  })

  it('a deleted file’s lines are numbered by its side before', () => {
    const rows = fileRows({ path: 'x', status: 'D', add: 0, del: 2, before: 'x\ny\n', omitted: false }, 0)
    expect(rows.filter(r => r.kind === 'line')).toEqual([
      { kind: 'line', file: 0, type: 'delete', text: 'x', old: 1, new: null },
      { kind: 'line', file: 0, type: 'delete', text: 'y', old: 2, new: null },
    ])
  })

  it('"no newline at end of file" is no line', () => {
    const rows = fileRows({ path: 'x', status: 'M', add: 1, del: 1, before: '1\n2', after: '1\n3', omitted: false }, 0)
    expect(rows.filter(r => r.kind === 'line').map(r => r.kind === 'line' && r.text)).toEqual(['1', '2', '3'])
  })

  it('a file with no texts to compare says why, with no lines', () => {
    expect(fileRows(BINARY, 0)).toEqual([{ kind: 'file', file: 0 }, { kind: 'note', file: 0, note: 'binary' }])
    expect(fileRows(OMITTED, 0)[1]).toEqual({ kind: 'note', file: 0, note: 'omitted' })
    // A submodule's pointer: the wire carries neither text nor mode.
    expect(fileRows({ path: 'sub', status: 'M', add: 0, del: 0, omitted: false }, 0)[1]).toEqual({ kind: 'note', file: 0, note: 'noText' })
    expect(fileRows({ path: 'x', status: 'T', add: 0, del: 0, before: 'a\n', after: 'a\n', omitted: false }, 0)[1]).toEqual({ kind: 'note', file: 0, note: 'noLines' })
  })

  it('a pair is compared line by line up to its bound of lines added and removed; over it, it says so, and every line is removed and added', () => {
    const f = (after: string) => ({ path: 'x', status: 'M', add: 0, del: 0, before: 'a\nb\nc\n', after, omitted: false })
    const shown = (rows: ReturnType<typeof fileRows>) => rows.slice(1).map(r => (r.kind === 'line' ? `${r.type} ${r.text} ${r.old} ${r.new}` : r.kind === 'hunk' ? r.text : r.kind === 'note' ? r.note : r.kind))
    // b kept, a and c rewritten: 4 lines added and removed, just at a bound of 4.
    expect(shown(fileRows(f('x\nb\ny\n'), 0, 4))).toEqual(['@@ -1,3 +1,3 @@', 'delete a 1 null', 'insert x null 1', 'context b 2 2', 'delete c 3 null', 'insert y null 3'])
    // One line more added: 5, just over it.
    expect(shown(fileRows(f('x\nb\ny\nz\n'), 0, 4))).toEqual([
      'tooDifferent',
      '@@ -1,3 +1,4 @@',
      'delete a 1 null',
      'delete b 2 null',
      'delete c 3 null',
      'insert x null 1',
      'insert b null 2',
      'insert y null 3',
      'insert z null 4',
    ])
    expect(MAX_EDIT).toBe(3000)
  })

  it('a page’s files are numbered on from the files read before it', () => {
    expect(rowsOf([B_TXT], 1).every(r => r.file === 1)).toBe(true)
  })

  it('the widest line counts a tab to the next stop of 4', () => {
    expect(widest(fileRows({ path: 'x', status: 'A', add: 1, del: 0, after: '\tab\n', omitted: false }, 0))).toBe(Math.max(6, '@@ -0,0 +1,1 @@'.length))
  })
})
