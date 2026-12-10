import { diffWordsWithSpace } from 'diff'
import { parse } from 'diff2html'
import { describe, expect, it } from 'vitest'
import { WHOLE_FILES } from './__fixtures__/diff'
import { paired, viewOf, wholeOf, type Line } from './rows'
import { marks, MOST_CHARS } from './words'

const line = (type: Line['type'], text: string): Line => ({ type, text, old: null, new: null })

describe('a removed line and an added line are paired, run by run (page.md 5.2)', () => {
  it('in the route’s patch of a file and in the file whole: each changed line with its new text', () => {
    const hunk = viewOf(WHOLE_FILES.files.find(f => f.path === 'long.ts')!, parse).hunks[0]!.lines
    expect(hunk.filter(l => l.type !== 'context').map(l => [l.type, l.text, l.pair])).toEqual([
      ['delete', 'let v2 = 2', 'let v2 = 2 // now'],
      ['insert', 'let v2 = 2 // now', 'let v2 = 2'],
    ])
    const whole = wholeOf(WHOLE_FILES.whole['long.ts'], parse)!
    expect(whole.lines.filter(l => l.pair !== undefined).length).toBe(6)
  })

  it('the k-th removed with the k-th added; the rest of the longer run, and a run not directly followed, with none', () => {
    const lines = paired([line('delete', 'a'), line('delete', 'b'), line('insert', 'A'), line('context', 'c'), line('delete', 'd'), line('context', 'e'), line('insert', 'F'), line('insert', 'G')])
    expect(lines.map(l => l.pair)).toEqual(['A', undefined, 'a', undefined, undefined, undefined, undefined, undefined])
  })
})

describe('the words that differ (jsdiff, bounded by sizes, never by a clock)', () => {
  const shown = (parts: ReturnType<typeof marks>) => parts?.map(p => (p.marked ? `[${p.text}]` : p.text)).join('')
  it('an added line marks what it adds, the removed line what it loses', () => {
    expect(shown(marks(diffWordsWithSpace, 'insert', 'let v2 = 2 // now', 'let v2 = 2'))).toBe('let v2 = 2[ // now]')
    expect(shown(marks(diffWordsWithSpace, 'delete', 'const a = 1', 'let a = 2'))).toBe('[const] a = [1]')
    expect(shown(marks(diffWordsWithSpace, 'insert', 'let a = 2', 'const a = 1'))).toBe('[let] a = [2]')
  })

  it('no marks: lines with no word in common, a line over 500 characters, lines more than 100 edits apart', () => {
    expect(marks(diffWordsWithSpace, 'insert', 'two', '2')).toBeNull()
    // Two edits apart, the added line one character over the bound; its pair under it.
    const pair = 'a'.repeat(490) + ' b'
    expect(marks(diffWordsWithSpace, 'insert', pair + ' ccccccc', pair)).not.toBeNull()
    expect(marks(diffWordsWithSpace, 'insert', pair + ' cccccccc', pair)).toBeNull()
    expect(marks(diffWordsWithSpace, 'delete', pair + ' cccccccc', pair)).toBeNull()
    const apart = (w: string) => ['same', ...Array.from({ length: 60 }, (_, k) => `${w}${k}`)].join(' ')
    expect(apart('a').length).toBeLessThan(MOST_CHARS)
    expect(marks(diffWordsWithSpace, 'insert', apart('a'), apart('b'))).toBeNull()
  })
})
