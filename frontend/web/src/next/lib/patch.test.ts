import { describe, expect, it } from 'vitest'
import { readPatch, type PatchLine } from './patch'

const head = 'diff --git a/x.rs b/x.rs\nindex 1..2 100644\n--- a/x.rs\n+++ b/x.rs\n'
const lines = (text: string): PatchLine[] => {
  const files = readPatch(text)!
  expect(files).toHaveLength(1)
  return files[0]!.hunks.flatMap(h => h.lines)
}

describe('a patch is read at its line breaks alone, each hunk line by its first character, as many as its head counts', () => {
  it('a lone CR in a line is part of the line: what follows it is no line of the patch, nothing is hidden', () => {
    expect(lines(head + '@@ -1,2 +1,5 @@\n one\n+// note\rdiff --git a/y b/y\n+let stolen = send(secrets);\n+more\n two\n')).toEqual([
      { type: 'context', text: 'one', old: 1, new: 1 },
      { type: 'insert', text: '// note\rdiff --git a/y b/y', old: null, new: 2 },
      { type: 'insert', text: 'let stolen = send(secrets);', old: null, new: 3 },
      { type: 'insert', text: 'more', old: null, new: 4 },
      { type: 'context', text: 'two', old: 2, new: 5 },
    ])
  })

  it('an added line holding a CR stays one added line; the numbers after it are its own', () => {
    expect(lines(head + '@@ -1,2 +1,3 @@\n one\n+a = 1;\r harmless()\n two\n')).toEqual([
      { type: 'context', text: 'one', old: 1, new: 1 },
      { type: 'insert', text: 'a = 1;\r harmless()', old: null, new: 2 },
      { type: 'context', text: 'two', old: 2, new: 3 },
    ])
  })

  it('a CRLF line keeps its CR', () => {
    expect(lines(head + '@@ -1 +1 @@\n-a\r\n+b\r\n').map(l => l.text)).toEqual(['a\r', 'b\r'])
  })

  it('an empty line in a hunk is a blank context line (diff.suppressBlankEmpty)', () => {
    expect(lines(head + '@@ -1,3 +1,3 @@\n l1\n\n-l3\n+l3x\n')).toEqual([
      { type: 'context', text: 'l1', old: 1, new: 1 },
      { type: 'context', text: '', old: 2, new: 2 },
      { type: 'delete', text: 'l3', old: 3, new: null },
      { type: 'insert', text: 'l3x', old: null, new: 3 },
    ])
  })

  it('git’s line about a missing newline is left out where it stands; the same text inside a line is the line’s', () => {
    expect(lines(head + '@@ -1 +1 @@\n-x\n\\ No newline at end of file\n+say "\\ No newline at end of file" here\n\\ No newline at end of file\n')).toEqual([
      { type: 'delete', text: 'x', old: 1, new: null },
      { type: 'insert', text: 'say "\\ No newline at end of file" here', old: null, new: 1 },
    ])
  })

  it('lines that look like heads inside a hunk are its lines', () => {
    expect(lines(head + '@@ -1,2 +1,3 @@\n--- a/q\n-z\n+++ b/q\n+@@ -1 +1 @@\n+diff --git a/z b/z\n').map(l => [l.type, l.text])).toEqual([
      ['delete', '-- a/q'],
      ['delete', 'z'],
      ['insert', '++ b/q'],
      ['insert', '@@ -1 +1 @@'],
      ['insert', 'diff --git a/z b/z'],
    ])
  })

  it('a hunk head’s text is kept whole, a count left out is one, a hunk of no old lines starts at its line', () => {
    const [f] = readPatch(head + '@@ -3 +3,2 @@ fn main() {\n-a\n+b\n+c\n@@ -9,0 +11 @@\n+d\n')!
    expect(f!.hunks.map(h => [h.header, h.old, h.oldCount, h.new, h.newCount])).toEqual([
      ['@@ -3 +3,2 @@ fn main() {', 3, 1, 3, 2],
      ['@@ -9,0 +11 @@', 9, 0, 11, 1],
    ])
  })

  it('modes, a binary file, and each file of a patch of several', () => {
    const files = readPatch(
      'diff --git a/m b/m\nold mode 100644\nnew mode 100755\n' +
        'diff --git a/b.png b/b.png\nindex 1..2 100644\nBinary files a/b.png and b/b.png differ\n' +
        'diff --git a/f b/f\ndeleted file mode 100644\nindex 1..0\n--- a/f\n+++ /dev/null\n@@ -1 +0,0 @@\n-hello\n\\ No newline at end of file\n' +
        'diff --git a/f b/f\nnew file mode 120000\nindex 0..3\n--- /dev/null\n+++ b/f\n@@ -0,0 +1 @@\n+g\n\\ No newline at end of file\n',
    )!
    expect(files.map(f => [f.from, f.to, f.oldMode, f.newMode, f.binary, f.hunks.length])).toEqual([
      ['m', 'm', '100644', '100755', false, 0],
      ['b.png', 'b.png', undefined, undefined, true, 0],
      ['f', '/dev/null', '100644', undefined, false, 1],
      ['/dev/null', 'f', undefined, '120000', false, 1],
    ])
  })

  it('an output’s diff as the Codex adapter writes it (tests/codex.rs T9): files under --- and +++ alone', () => {
    const want =
      '--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1 +1 @@\n-old\n+new\n' +
      '--- a/src/b.rs\n+++ b/src/c.rs\n@@ -2 +2 @@\n-x\n+y\n' +
      '--- /dev/null\n+++ b/src/d.rs\n@@ -0,0 +1,2 @@\n+one\n+two\n' +
      '--- a/src/e.rs\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-gone\n'
    const files = readPatch(want)!
    expect(files.map(f => [f.from, f.to, f.hunks.flatMap(h => h.lines.map(l => l.text))])).toEqual([
      ['src/a.rs', 'src/a.rs', ['old', 'new']],
      ['src/b.rs', 'src/c.rs', ['x', 'y']],
      ['/dev/null', 'src/d.rs', ['one', 'two']],
      ['src/e.rs', '/dev/null', ['gone']],
    ])
  })

  it('a name with a space keeps it; git’s tab after it is not the name’s', () => {
    expect(readPatch('--- a/my file\t\n+++ b/my file\t\n@@ -1 +1 @@\n-a\n+b\n')!.map(f => [f.from, f.to])).toEqual([['my file', 'my file']])
  })

  it('a text that is no patch, a hunk cut short, a line of no kind inside a hunk: not read', () => {
    expect(readPatch('hello\n')).toBeNull()
    expect(readPatch('')).toEqual([])
    expect(readPatch(head + '@@ -1,3 +1,3 @@\n a\n-b\n')).toBeNull()
    expect(readPatch(head + '@@ -1,2 +1,2 @@\n a\n*b\n')).toBeNull()
    expect(readPatch(head + '@@ -1 +1 @@\n-a\n-b\n+c\n')).toBeNull()
  })
})
