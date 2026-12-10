import { describe, expect, it } from 'vitest'
import { readPatch, unquote, type PatchLine } from './patch'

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

  it('git’s line about a missing newline is kept on the line it follows, that side’s; the same text inside a line is the line’s', () => {
    expect(lines(head + '@@ -1 +1 @@\n-x\n\\ No newline at end of file\n+say "\\ No newline at end of file" here\n\\ No newline at end of file\n')).toEqual([
      { type: 'delete', text: 'x', old: 1, new: null, noNewline: true },
      { type: 'insert', text: 'say "\\ No newline at end of file" here', old: null, new: 1, noNewline: true },
    ])
    // The review's case: "x" made "x" and a line feed; the line feed is the whole change.
    expect(lines(head + '@@ -1 +1 @@\n-x\n\\ No newline at end of file\n+x\n')).toEqual([
      { type: 'delete', text: 'x', old: 1, new: null, noNewline: true },
      { type: 'insert', text: 'x', old: null, new: 1 },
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

// git's own patch of the review's probe (git diff --cached -M): a pure rename, a binary edit, a
// mode change, and an edit of a file whose name holds a tab and a non-ASCII character, which
// git writes C-quoted (core.quotePath on, git's default).
const METADATA =
  'diff --git a/before b/after\nsimilarity index 100%\nrename from before\nrename to after\n' +
  'diff --git a/bin b/bin\nindex 20b5be9..97cc663 100644\nBinary files a/bin and b/bin differ\n' +
  'diff --git a/m b/m\nold mode 100644\nnew mode 100755\n' +
  'diff --git "a/tab\\t\\346\\227\\245" "b/tab\\t\\346\\227\\245"\nindex 489ce0f..3e5126c 100644\n--- "a/tab\\t\\346\\227\\245"\n+++ "b/tab\\t\\346\\227\\245"\n' +
  '@@ -1 +1 @@\n-old\n\\ No newline at end of file\n+new\n\\ No newline at end of file\n'

describe('the reader accounts for every line of the patch, or reads none of it', () => {
  it('a signed row beyond the lines a hunk counts: not read', () => {
    expect(readPatch(head + '@@ -1 +1 @@\n-a\n+b\n+c\n')).toBeNull()
    expect(readPatch(head + '@@ -1 +1 @@\n-a\n+b\n-c\n')).toBeNull()
    expect(readPatch(head + '@@ -1 +1 @@\n-a\n+b\n context\n')).toBeNull()
  })

  it('a backslash record that is not git’s, or not right after a line of the hunk: not read', () => {
    expect(readPatch(head + '@@ -1 +1 @@\n-a\n\\ hidden text\n+b\n')).toBeNull()
    expect(readPatch(head + '@@ -1 +1 @@\n-a\n+b\n\\ hidden text\n')).toBeNull()
    expect(readPatch(head + '@@ -1 +1 @@\n\\ No newline at end of file\n-a\n+b\n')).toBeNull()
    expect(readPatch(head + '@@ -1 +1 @@\n-a\n\\ No newline at end of file\n\\ No newline at end of file\n+b\n')).toBeNull()
    expect(readPatch(head + '@@ -1 +1 @@\n-a\n+b\n\\ No newline at end of file\n\\ No newline at end of file\n')).toBeNull()
  })

  it('a line of no kind between files or after a hunk, a head after a hunk, a +++ not after its ---: not read', () => {
    expect(readPatch(head + '@@ -1 +1 @@\n-a\n+b\nhello\n')).toBeNull()
    expect(readPatch(head + '@@ -1 +1 @@\n-a\n+b\n\n')).toBeNull()
    expect(readPatch(head + '@@ -1 +1 @@\n-a\n+b\nold mode 100644\n')).toBeNull()
    expect(readPatch('diff --git a/x b/x\nsome words\n')).toBeNull()
    expect(readPatch('diff --git a/x b/x\nold mode 100644\nold mode 100755\nnew mode 100755\n')).toBeNull()
    expect(readPatch('diff --git a/x b/x\n+++ b/x\n')).toBeNull()
    expect(readPatch('diff --git a/x b/x\n--- a/x\n@@ -1 +1 @@\n-a\n+b\n')).toBeNull()
  })

  it('names that disagree between git’s head and the file’s other lines: not read', () => {
    expect(readPatch('diff --git a/x b/x\n--- a/y\n+++ b/y\n@@ -1 +1 @@\n-a\n+b\n')).toBeNull()
    expect(readPatch('diff --git a/x b/y\nrename from x\nrename to z\n')).toBeNull()
    expect(readPatch('diff --git a/x b/y\nold mode 100644\nnew mode 100755\n')).toBeNull()
  })

  it('a binary patch’s data is not read: the whole patch is shown as it is', () => {
    expect(readPatch('diff --git a/b b/b\nindex 1..2 100644\nGIT binary patch\nliteral 3\nKcmZ?l00000\n\nliteral 3\nKcmZ?l00000\n\n')).toBeNull()
  })

  it('a rename, a binary file and a mode change keep the lines git writes of them; a quoted name is decoded (git’s own patch)', () => {
    const files = readPatch(METADATA)!
    expect(files.map(f => [f.from, f.to, f.oldMode, f.newMode, f.binary, f.heads, f.hunks.length])).toEqual([
      ['before', 'after', undefined, undefined, false, ['similarity index 100%', 'rename from before', 'rename to after'], 0],
      ['bin', 'bin', undefined, undefined, true, ['Binary files a/bin and b/bin differ'], 0],
      ['m', 'm', '100644', '100755', false, ['old mode 100644', 'new mode 100755'], 0],
      ['tab\t日', 'tab\t日', undefined, undefined, false, [], 1],
    ])
  })

  it('git’s C-quoting: every escape it writes, a name with a space and " b/" in it', () => {
    const [f] = readPatch('diff --git "a/q\\"\\\\\\a\\b\\f\\n\\r\\t\\v\\001\\177" "b/q\\"\\\\\\a\\b\\f\\n\\r\\t\\v\\001\\177"\nnew file mode 100644\nindex 0000000..e69de29\n')!
    expect([f!.from, f!.to]).toEqual(['q"\\\x07\b\f\n\r\t\v\x01\x7f', 'q"\\\x07\b\f\n\r\t\v\x01\x7f'])
    const [g] = readPatch('diff --git a/x b/y b/x b/y\nold mode 100644\nnew mode 100755\n')!
    expect([g!.from, g!.to]).toEqual(['x b/y', 'x b/y'])
    expect(readPatch('diff --git "a/x\\q" "b/x\\q"\nold mode 100644\nnew mode 100755\n')).toBeNull()
    expect(readPatch('diff --git "a/x "b/x"\nold mode 100644\nnew mode 100755\n')).toBeNull()
  })
})

describe('a name is its bytes: decoded only when they are UTF-8, a binary line’s names checked against the file’s', () => {
  it('bytes that are not UTF-8 are no name; a byte order mark is the name’s (the review’s inputs)', () => {
    expect(unquote('"\\377"')).toBeNull()
    expect(unquote('"\\357\\273\\277x"')).toEqual({ name: '﻿x', end: 15 })
    expect(readPatch('diff --git "a/\\377" "b/\\377"\nold mode 100644\nnew mode 100755\n')).toBeNull()
    expect(readPatch('diff --git "a/\\357\\273\\277x" "b/\\357\\273\\277x"\nold mode 100644\nnew mode 100755\n')!.map(f => [f.from, f.to])).toEqual([['﻿x', '﻿x']])
  })

  it('a binary file’s line names the file git’s head names, or the patch is not read', () => {
    expect(readPatch('diff --git a/x b/x\nindex 1..2 100644\nBinary files a/y and b/y differ\n')).toBeNull()
    expect(readPatch('diff --git a/x b/x\nindex 1..2 100644\nBinary files a/x and b/x but more differ\n')).toBeNull()
    // The review's quoted case, and a new and a moved binary file.
    expect(readPatch('diff --git "a/a\\tb" "b/a\\tb"\nBinary files "a/a\\tb" and "b/a\\tb" differ\n')!.map(f => [f.from, f.to])).toEqual([['a\tb', 'a\tb']])
    expect(readPatch('diff --git a/n b/n\nnew file mode 100644\nindex 0000000..1\nBinary files /dev/null and b/n differ\n')!.map(f => [f.from, f.to])).toEqual([['/dev/null', 'n']])
    expect(readPatch('diff --git a/p b/q\nsimilarity index 90%\nrename from p\nrename to q\nindex 1..2 100644\nBinary files a/p and b/q differ\n')!.map(f => [f.from, f.to])).toEqual([['p', 'q']])
    expect(readPatch('diff --git a/p b/q\nsimilarity index 90%\nrename from p\nrename to q\nindex 1..2 100644\nBinary files a/p and b/z differ\n')).toBeNull()
  })
})

describe('a patch framed with CR LF is not read: its frame is not its names', () => {
  it('a head ending in CR: not read (the review’s case, and git’s heads); a hunk head’s function text from a CR LF file is kept', () => {
    const h = '--- a/x\n+++ b/x\n'
    expect(readPatch(h.replaceAll('\n', '\r\n') + '@@ -1 +1 @@\r\n-x\r\n+y\r\n')).toBeNull()
    expect(readPatch('diff --git a/x b/x\r\nold mode 100644\r\nnew mode 100755\r\n')).toBeNull()
    expect(readPatch(h + '@@ -1 +1 @@\r\n-x\r\n+y\r\n')).toBeNull()
    const [f] = readPatch(h + '@@ -1,2 +1,2 @@ fn main() {\r\n a\r\n-x\r\n+y\r\n')!
    expect(f!.hunks.map(k => k.header)).toEqual(['@@ -1,2 +1,2 @@ fn main() {\r'])
    expect(f!.hunks[0]!.lines.map(l => l.text)).toEqual(['a\r', 'x\r', 'y\r'])
  })
})
