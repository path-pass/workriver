// Colouring (page.md 5.2), each language on a small real file (__fixtures__/code/), read from
// disk as the repository holds it.
import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import { WHOLE_FILES } from './__fixtures__/diff'
import { colourer, colouredBy, colourLines, lezer, MOST_LINE, MOST_STEPS, numbers, pieces, type Budget, type Colourer, type Parser } from './colour'
import { viewOf, wholeOf, type Line } from './rows'

const sample = (ext: string) => readFileSync(join(dirname(fileURLToPath(import.meta.url)), '__fixtures__', 'code', `sample.${ext}`), 'utf8')
/** Each coloured token of `text` as "its text|its classes". */
const tokens = (colour: Colourer, text: string) => {
  const src = text.split('\n')
  return colour(text, { steps: MOST_STEPS }).flatMap((l, k) => l.map(s => `${src[k]!.slice(s.from, s.to)}|${s.cls}`))
}
const budget = (): Budget => ({ steps: MOST_STEPS })

describe('each language, on a small real file', () => {
  const EXPECTED: Record<string, string[]> = {
    ts: ['// A small module.|tok-comment', 'interface|tok-keyword', 'Item|tok-typeName', "'utf8'|tok-string", 'load|tok-variableName tok-definition'],
    tsx: ['function|tok-keyword', 'section|tok-typeName', "'react'|tok-string"],
    js: ['/* Counts the words of a text. */|tok-comment', '/\\s+/|tok-string2', '10|tok-number'],
    jsx: ['const|tok-keyword', 'p|tok-typeName'],
    rs: ['/// A point on a plane.|tok-comment', 'struct|tok-keyword', 'f64|tok-typeName', '3.0|tok-number'],
    json: ['"name"|tok-propertyName', '"app"|tok-string', '3|tok-number', 'true|tok-bool'],
    css: ["/* The page's frame. */|tok-comment", 'frame|tok-className', 'display|tok-propertyName', '0|tok-number'],
    html: ['<!-- The shell. -->|tok-comment', 'main|tok-typeName', 'lang|tok-propertyName', '"en"|tok-string'],
    py: ["# Reads a file's lines.|tok-comment", 'def|tok-keyword', 'lines|tok-variableName tok-definition', 'True|tok-bool'],
    go: ['// Package hello says hello.|tok-comment', 'func|tok-keyword', 'Greeter|tok-typeName', '"fmt"|tok-string'],
    toml: ['# The workspace.|tok-comment', '[workspace]|tok-atom', 'members|tok-propertyName', '"2"|tok-string', 'true|tok-atom', '3|tok-number'],
    sh: ['# Builds the page.|tok-comment', 'if|tok-keyword', '$CI|tok-variableName tok-definition', '"in CI"|tok-string', 'echo|tok-variableName2'],
  }
  for (const [ext, expected] of Object.entries(EXPECTED))
    it(`.${ext}`, async () => {
      expect(colouredBy(`dir/sample.${ext}`)).toBe(ext)
      const got = tokens(await colourer(ext), sample(ext))
      for (const t of expected) expect(got).toContain(t)
    })

  it('every extension named, and none other: .mjs .cjs .mts .cts .htm .bash .zsh as their kin; .txt, a name with no extension, YAML and Markdown plain', () => {
    expect(['a.mjs', 'a.cjs', 'a.mts', 'a.cts', 'a.htm', 'a.bash', 'a.zsh', 'A.TS'].map(colouredBy)).toEqual(['mjs', 'cjs', 'mts', 'cts', 'htm', 'bash', 'zsh', 'ts'])
    expect(['a.txt', 'Makefile', '.bashrc', 'a.yaml', 'a.yml', 'a.md', 'a.markdown'].map(colouredBy)).toEqual([null, null, null, null, null, null, null])
  })
})

describe('what is parsed as one text', () => {
  it('a hunk: its old side and its new side each as one; a removed line takes the old side’s colours, the others the new side’s', async () => {
    const ts = await colourer('ts')
    const hunk = viewOf(WHOLE_FILES.files.find(f => f.path === 'long.ts')!).hunks[0]!.lines
    const colours = colourLines(ts, hunk, budget())
    expect(colours.size).toBe(hunk.length)
    const at = (l: Line) => colours.get(numbers(l))!.map(s => `${l.text.slice(s.from, s.to)}|${s.cls}`)
    expect(at(hunk.find(l => l.type === 'insert')!)).toEqual(['let|tok-keyword', 'v2|tok-variableName tok-definition', '=|tok-operator', '2|tok-number', '// now|tok-comment'])
  })

  it('a hunk starting inside a comment is coloured wrong, the file whole right (page.md says so)', async () => {
    const ts = await colourer('ts')
    const line = (text: string, n: number): Line => ({ type: 'context', text, old: n, new: n })
    const inside = [line('still a comment', 2), line('*/ const a = 1', 3)]
    const whole = [line('/*', 1), ...inside]
    expect(colourLines(ts, inside, budget()).get('2:2')!.map(s => s.cls)).not.toEqual(['tok-comment'])
    expect(colourLines(ts, whole, budget()).get('2:2')!.map(s => s.cls)).toEqual(['tok-comment'])
    // The route's whole file: every line of it coloured.
    const w = wholeOf(WHOLE_FILES.whole['long.ts'])!
    expect(colourLines(ts, w.lines, budget()).size).toBe(w.lines.length)
  })
})

/** Rust's parser, its steps counted. */
const counted = async () => {
  const { parser } = await import('@lezer/rust')
  const n = { steps: 0 }
  const p: Parser = {
    startParse: text => {
      const parse = parser.startParse(text)
      return {
        advance: () => (n.steps++, parse.advance()),
        get parsedPos() {
          return parse.parsedPos
        },
        stopAt: (pos: number) => parse.stopAt(pos),
      }
    },
  }
  return { colour: await lezer(Promise.resolve(p)), n }
}
const context = (texts: string[], from = 1): Line[] => texts.map((text, k) => ({ type: 'context', text, old: from + k, new: from + k }))

describe('the work of colouring a file is bounded by a count of steps, never by a clock', () => {
  it('the reviewer’s nested Rust (120 KB of braces): its steps counted and stopped, nothing thrown out of it', async () => {
    const { colour, n } = await counted()
    const lines = context(('fn a(){' + '{\n'.repeat(60_000)).split('\n'))
    const b = budget()
    expect(() => colourLines(colour, lines, b)).not.toThrow()
    // The new side's parse stopped at the file's steps and closed in a few more; the old side's never started.
    expect(n.steps).toBeGreaterThanOrEqual(MOST_STEPS)
    expect(n.steps).toBeLessThanOrEqual(MOST_STEPS + 10)
  })

  it('a file’s texts share its steps: a second hunk gets what the first left', async () => {
    const { colour, n } = await counted()
    const big = context(Array.from({ length: 40_000 }, (_, k) => `let a${k} = ${k};`))
    const after = context(['let b = 1;'], 50_000)
    const b = budget()
    const top = colourLines(colour, big, b)
    // Coloured from its top as far as the steps reached, the rest plain.
    expect(top.get('1:1')!.length).toBeGreaterThan(0)
    expect(top.get('40000:40000')).toEqual([])
    expect(b.steps).toBeLessThanOrEqual(0)
    const got = colourLines(colour, after, b)
    expect(got.get('50000:50000') ?? []).toEqual([])
    expect(n.steps).toBeLessThanOrEqual(MOST_STEPS + 10)
  })

  it('a parser that throws on a text (a nesting deeper than the stack) leaves that text plain; the page goes on', async () => {
    const throwing: Parser = {
      startParse: () => ({
        advance: () => {
          throw new RangeError('Maximum call stack size exceeded')
        },
        parsedPos: 0,
        stopAt: () => {},
      }),
    }
    const colour = await lezer(Promise.resolve(throwing))
    expect(colourLines(colour, context(['let a = 1']), budget()).get('1:1') ?? []).toEqual([])
  })

  it('a stream mode counts its tokens against the same steps', async () => {
    const sh = await colourer('sh')
    const lines = context(Array.from({ length: MOST_STEPS }, () => 'echo $A'))
    const b = budget()
    const got = colourLines(sh, lines, b)
    expect(got.get('1:1')!.length).toBeGreaterThan(0)
    expect(got.get(`${MOST_STEPS}:${MOST_STEPS}`) ?? []).toEqual([])
    expect(b.steps).toBeLessThanOrEqual(0)
  })

  it('a line over 1,000 characters is not coloured', async () => {
    const ts = await colourer('ts')
    expect([...colourLines(ts, context(['let a = 1', `const a = '${'x'.repeat(MOST_LINE)}'`]), budget()).keys()]).toEqual(['1:1'])
  })

  it('a line is cut where its colours and its marked words change', () => {
    expect(pieces('let a = 2', [{ from: 0, to: 3, cls: 'k' }, { from: 8, to: 9, cls: 'n' }], [{ from: 4, to: 9 }])).toEqual([
      { text: 'let', cls: 'k', marked: false },
      { text: ' ', cls: '', marked: false },
      { text: 'a = ', cls: '', marked: true },
      { text: '2', cls: 'n', marked: true },
    ])
  })
})
