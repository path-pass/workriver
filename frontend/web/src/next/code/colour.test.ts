// Colouring (page.md 5.2), each language on a small real file (__fixtures__/code/), read from
// disk as the repository holds it.
import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { parse } from 'diff2html'
import { describe, expect, it } from 'vitest'
import { WHOLE_FILES } from './__fixtures__/diff'
import { colourer, colouredBy, colourLines, MOST_LINE, MOST_TEXT, numbers, pieces, type Colourer } from './colour'
import { viewOf, wholeOf, type Line } from './rows'

const sample = (ext: string) => readFileSync(join(dirname(fileURLToPath(import.meta.url)), '__fixtures__', 'code', `sample.${ext}`), 'utf8')
/** Each coloured token of `text` as "its text|its classes". */
const tokens = (colour: Colourer, text: string) => {
  const src = text.split('\n')
  return colour(text).flatMap((l, k) => l.map(s => `${src[k]!.slice(s.from, s.to)}|${s.cls}`))
}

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
    // Lezer's YAML leaves a plain value (`30`, `suite`) untagged: keys, comments, punctuation only.
    yaml: ['# A workflow.|tok-comment', 'timeout-minutes|tok-propertyName tok-definition', '[|tok-punctuation'],
    md: [' Getting started|tok-heading', '#|tok-heading tok-meta', 'one|tok-strong', 'docs/guide.md|tok-link tok-url'],
    toml: ['# The workspace.|tok-comment', '[workspace]|tok-atom', 'members|tok-propertyName', '"2"|tok-string', 'true|tok-atom', '3|tok-number'],
    sh: ['# Builds the page.|tok-comment', 'if|tok-keyword', '$CI|tok-variableName tok-definition', '"in CI"|tok-string', 'echo|tok-variableName2'],
  }
  for (const [ext, expected] of Object.entries(EXPECTED))
    it(`.${ext}`, async () => {
      expect(colouredBy(`dir/sample.${ext}`)).toBe(ext)
      const got = tokens(await colourer(ext), sample(ext))
      for (const t of expected) expect(got).toContain(t)
    })

  it('every extension named, and none other: .mjs .cjs .mts .cts .htm .yml .markdown .bash .zsh as their kin; .txt and a name with no extension plain', () => {
    expect(['a.mjs', 'a.cjs', 'a.mts', 'a.cts', 'a.htm', 'a.yml', 'a.markdown', 'a.bash', 'a.zsh', 'A.TS'].map(colouredBy)).toEqual(['mjs', 'cjs', 'mts', 'cts', 'htm', 'yml', 'markdown', 'bash', 'zsh', 'ts'])
    expect(['a.txt', 'Makefile', '.bashrc'].map(colouredBy)).toEqual([null, null, null])
  })
})

describe('what is parsed as one text', () => {
  it('a hunk: its old side and its new side each as one; a removed line takes the old side’s colours, the others the new side’s', async () => {
    const ts = await colourer('ts')
    const hunk = viewOf(WHOLE_FILES.files.find(f => f.path === 'long.ts')!, parse).hunks[0]!.lines
    const colours = colourLines(ts, hunk)
    expect(colours.size).toBe(hunk.length)
    const at = (l: Line) => colours.get(numbers(l))!.map(s => `${l.text.slice(s.from, s.to)}|${s.cls}`)
    expect(at(hunk.find(l => l.type === 'insert')!)).toEqual(['let|tok-keyword', 'v2|tok-variableName tok-definition', '=|tok-operator', '2|tok-number', '// now|tok-comment'])
  })

  it('a hunk starting inside a comment is coloured wrong, the file whole right (page.md says so)', async () => {
    const ts = await colourer('ts')
    const line = (text: string, n: number): Line => ({ type: 'context', text, old: n, new: n })
    const inside = [line('still a comment', 2), line('*/ const a = 1', 3)]
    const whole = [line('/*', 1), ...inside]
    expect(colourLines(ts, inside).get('2:2')!.map(s => s.cls)).not.toEqual(['tok-comment'])
    expect(colourLines(ts, whole).get('2:2')!.map(s => s.cls)).toEqual(['tok-comment'])
    // The route's whole file: every line of it coloured.
    const w = wholeOf(WHOLE_FILES.whole['long.ts'], parse)!
    expect(colourLines(ts, w.lines).size).toBe(w.lines.length)
  })

  it('bounds by size alone: a side over 128 KiB is not coloured, nor a line over 1,000 characters', async () => {
    const ts = await colourer('ts')
    const line = (text: string, n: number): Line => ({ type: 'context', text, old: n, new: n })
    const long = line(`const a = '${'x'.repeat(MOST_LINE)}'`, 2)
    expect([...colourLines(ts, [line('let a = 1', 1), long]).keys()]).toEqual(['1:1'])
    const many = Array.from({ length: MOST_TEXT / 64 + 1 }, (_, k) => line(`let a${k} = ${'1'.repeat(50)}`.padEnd(63), k + 1))
    expect(many.map(l => l.text).join('\n').length).toBeGreaterThan(MOST_TEXT)
    expect(colourLines(ts, many).size).toBe(0)
    expect(colourLines(ts, many.slice(0, 100)).size).toBe(100)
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
