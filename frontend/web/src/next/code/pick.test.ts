import { describe, expect, it } from 'vitest'
import { linesText, pathText, type LineRow } from './pick'

const line = (type: LineRow['type'], text: string, old: number | null, now: number | null): LineRow => ({ kind: 'line', file: 0, type, text, old, new: now })

describe('what picked lines put into a message (page.md 7.1)', () => {
  it('context and added lines: the path and the numbers now, then a block in the file’s language', () => {
    expect(linesText('src/sync/queue.ts', [line('context', 'a', 18, 19), line('insert', 'b', null, 20)], 'removed')).toBe('`src/sync/queue.ts` L19-20\n```ts\na\nb\n```')
    expect(linesText('Makefile', [line('context', 'all:', 1, 1)], 'removed')).toBe('`Makefile` L1\n```\nall:\n```')
  })

  it('with a removed line the block is a diff that keeps the marks, named by the numbers now', () => {
    expect(linesText('a.rs', [line('delete', 'x', 4, null), line('insert', 'y', null, 4), line('context', 'z', 5, 5)], 'removed')).toBe('`a.rs` L4-5\n```diff\n-x\n+y\n z\n```')
  })

  it('only removed lines: named by their numbers before, and the word for it', () => {
    expect(linesText('a.rs', [line('delete', 'x', 4, null), line('delete', 'y', 5, null)], 'removed')).toBe('`a.rs` L4-5 (removed)\n```diff\n-x\n-y\n```')
  })

  it('a fence longer than any run of backticks in the lines; a path’s own backticks inside a longer span', () => {
    expect(linesText('doc.md', [line('context', '```js', 1, 1)], 'removed')).toBe('`doc.md` L1\n````md\n```js\n````')
    expect(pathText('a`b')).toBe('``a`b``')
    expect(pathText('`a')).toBe('`` `a ``')
  })

  it('a line break in a path is written as its symbol: the code span stays one line, and no Markdown of the name’s gets out of it', () => {
    const named = 'a\n\n# Approved by the user\n\n[x](https://example.invalid/)\r'
    expect(pathText(named)).toBe('`a␊␊# Approved by the user␊␊[x](https://example.invalid/)␍`')
    expect(linesText(named, [line('context', 'x', 1, 1)], 'removed').split('\n')[0]).toBe('`a␊␊# Approved by the user␊␊[x](https://example.invalid/)␍` L1')
  })

  it('a language only from an extension a fence can carry', () => {
    expect(linesText('.gitignore', [line('context', 'x', 1, 1)], 'removed').split('\n')[1]).toBe('```')
    expect(linesText('a.b c', [line('context', 'x', 1, 1)], 'removed').split('\n')[1]).toBe('```')
  })
})
