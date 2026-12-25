// The page's tests (e2e/, case/) assert what the page shows by an assertion that retries:
// a value read once is the page of one moment, and a run is red when the moment was another
// (https://playwright.dev/docs/test-assertions#non-retrying-assertions). An assertion on a
// value read once fails here, unless `// once: <why>` stands over it, or over the statement
// that read the value: boxes compared at one instant, what the page itself recorded.
//
// eslint-plugin-playwright's prefer-web-first-assertions and prefer-to-have-count were turned
// down: they reported 13 of the 162 places there were and do not see `evaluate`, where 43 of the
// 75 that had to wait were; they cost 72 entries in node_modules, 42 MB, and a second TypeScript.
//
// A retry has to read again itself: a value read before it is the same old one each time.
//
// It goes by names (READS; `url()` is the page's unless it is asked of `r`, `request`, `response`
// or a `request()`), through variables and through helpers of the file or imported by it.
// It lets through a value pushed into an array or set on an object, a helper reached in any other
// way, and in a retry a local function that only gives back a value read outside it (`const saved =
// () => n`). Keep it so: it is a reminder, not a type checker.
import { readdirSync, readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { parseSync } from 'vite'
import { expect, it } from 'vitest'

const READS = new Set(['allInnerTexts', 'allTextContents', 'ariaSnapshot', 'boundingBox', 'count', 'evaluate', 'evaluateAll', 'evaluateHandle', 'getAttribute', 'innerHTML', 'innerText', 'inputValue', 'isChecked', 'isDisabled', 'isEditable', 'isEnabled', 'isHidden', 'isVisible', 'jsonValue', 'textContent', 'title', 'url'])
/** Playwright's own matchers, which retry (its list of them, by name). */
const RETRIES = /^to(Be(Attached|Checked|Disabled|Editable|Empty|Enabled|Focused|Hidden|InViewport|Visible|OK)|ContainText|ContainClass|Have(Accessible\w+|Attribute|Class|Count|CSS|Id|JSProperty|Role|Screenshot|Text|Title|URL|Values?)|MatchAriaSnapshot)$/

// eslint-style syntax nodes: `type`, `start`, `end`, and children by name.
type Node = any
/** A request's or a response's address, not the page's. */
const isRequest = (n: Node) => /^(r|request|response)$/.test(n.name) || n.callee?.property?.name === 'request'
const isFunction = (n: Node) => /Function/.test(n.type)
const isScope = (n: Node) => /^(BlockStatement|Program|ForOfStatement|ForStatement)$/.test(n.type)
const children = (n: Node): Node[] => Object.values(n).flat().filter((v: any) => typeof v?.type === 'string')
const named = (p: Node): string[] =>
  p === null ? [] : p.type === 'Identifier' ? [p.name] : p.type === 'ObjectPattern' ? p.properties.flatMap((x: Node) => named(x.value ?? x.argument)) : p.type === 'ArrayPattern' ? p.elements.flatMap(named) : p.type === 'AssignmentPattern' ? named(p.left) : []

class File {
  readonly nodes: Node[] = []
  readonly up = new Map<Node, Node>()
  /** By scope and name, what each variable is given. */
  readonly given = new Map<Node, Map<string, Node[]>>()
  /** The helpers that give back what they read; a method's name starts with a dot. */
  readonly readers = new Set<string>()
  readonly marks = new Set<number>()
  constructor(readonly name: string, readonly text: string) {
    const { program, comments, errors } = parseSync(name, text)
    if (errors.length > 0) throw new Error(`${name}: ${errors[0]!.message}`)
    const walk = (n: Node, up: Node) => (this.nodes.push(n), this.up.set(n, up), children(n).forEach(c => walk(c, n)))
    walk(program, null)
    // A mark holds to the end of its comment, however many lines that has.
    const lines = text.split('\n')
    for (const c of comments) if (/^\s*once: \S/.test(c.value)) for (let l = this.line(c.start); ; l++) { this.marks.add(l); if (!/^\s*\/\//.test(lines[l] ?? '')) break }
    for (const n of this.nodes) {
      if (n.type !== 'VariableDeclarator') continue
      let scope = this.up.get(this.up.get(n))
      while (!isScope(scope)) scope = this.up.get(scope)
      const value = n.init ?? (scope.type === 'ForOfStatement' ? scope.right : null)
      if (!this.given.has(scope)) this.given.set(scope, new Map())
      for (const x of named(n.id)) this.given.get(scope)!.set(x, value && !isFunction(value) ? [value] : [])
    }
    for (const n of this.nodes) if (n.type === 'AssignmentExpression' && n.left.type === 'Identifier' && !isFunction(n.right)) this.of(n.left).push(n.right)
  }
  line(at: number) { return this.text.slice(0, at).split('\n').length }
  /** What the variable `id` names is given, in the nearest scope that has it. */
  of(id: Node): Node[] {
    for (let s = this.up.get(id); s; s = this.up.get(s)) {
      if (isFunction(s) && s.params.some((p: Node) => named(p).includes(id.name))) return []
      const found = this.given.get(s)?.get(id.name)
      if (found) return found
    }
    return []
  }
  marked(n: Node) {
    while (n && (n.type === 'BlockStatement' || !/(Statement|VariableDeclaration)$/.test(n.type))) n = this.up.get(n)
    return !!n && this.marks.has(this.line(n.start) - 1)
  }
}

function readOnce(texts: Record<string, string>): string[] {
  const files = Object.entries(texts).map(([name, text]) => new File(name, text))
  const from = (f: File, name: string) => {
    const i = f.nodes.find(n => n.type === 'ImportDeclaration' && n.source.value.startsWith('./') && n.specifiers.some((s: Node) => s.local.name === name))
    return i && files.find(x => x.name === join(f.name, '..', `${i.source.value}.ts`))
  }
  const reader = (f: File, name: string) => f.readers.has(name) || from(f, name)?.readers.has(name) === true
  /** Whether the value of `n` was read of the page; with `inside`, whether by a read made in there. */
  const reads = (f: File, n: Node, inside?: Node, seen = new Set<Node>()): boolean => {
    if (isFunction(n)) return false
    if (n.type === 'CallExpression') {
      const c = n.callee
      if (c.type === 'Identifier' && c.name === 'expect') return false
      if (c.type === 'Identifier' && reader(f, c.name)) return true
      if (c.type === 'MemberExpression' && !c.computed && ((READS.has(c.property.name) && !(c.property.name === 'url' && isRequest(c.object))) || f.readers.has(`.${c.property.name}`))) return true
    }
    if (n.type === 'Identifier') {
      const p = f.up.get(n)
      if ((p.type === 'MemberExpression' && p.property === n && !p.computed) || (p.type === 'Property' && p.key === n && !p.shorthand)) return false
      return f.of(n).some(v => !seen.has(v) && (seen.add(v), !(inside && (v.start < inside.start || v.end > inside.end)) && !f.marked(v) && reads(f, v, inside, seen)))
    }
    return children(n).some(c => reads(f, c, inside, seen))
  }
  const returned = (n: Node): Node[] => (isFunction(n) ? [] : n.type === 'ReturnStatement' ? [n.argument].filter(Boolean) : children(n).flatMap(returned))
  for (let more = true; more; ) {
    more = false
    for (const f of files)
      for (const n of f.nodes) {
        if (!isFunction(n) || !n.body) continue
        const p = f.up.get(n)
        const name = n.id?.name ?? (p.type === 'VariableDeclarator' ? p.id.name : p.type === 'Property' ? `.${p.key.name}` : undefined)
        if (name === undefined || f.readers.has(name)) continue
        if ((n.body.type === 'BlockStatement' ? returned(n.body) : [n.body]).some((v: Node) => reads(f, v))) f.readers.add(name), (more = true)
      }
  }
  const isPoll = (n: Node) => n.callee.object?.name === 'expect' && n.callee.property?.name === 'poll'
  /** The body that is run again and again, of a `toPass`, that `n` stands in. */
  const retry = (f: File, n: Node): Node => {
    for (let q = n, p = f.up.get(n); p; q = p, p = f.up.get(p))
      if (isFunction(q) && p.type === 'CallExpression' && (isPoll(p) || f.up.get(p)?.property?.name === 'toPass')) return q
  }
  return files.flatMap(f =>
    f.nodes.flatMap(n => {
      if (n.type !== 'CallExpression' || !n.arguments[0]) return []
      const poll = isPoll(n)
      if (!poll && n.callee.name !== 'expect' && !(n.callee.object?.name === 'expect' && n.callee.property?.name === 'soft')) return []
      let m = f.up.get(n)
      while (/^(not|resolves|rejects)$/.test(m?.property?.name)) m = f.up.get(m)
      if ((!poll && RETRIES.test(m?.property?.name)) || f.marked(n)) return []
      const [given] = n.arguments
      const inside = poll ? given : retry(f, n)
      const values = !poll ? [given] : !isFunction(given) ? [] : given.body.type === 'BlockStatement' ? returned(given.body) : [given.body]
      if (!values.some((v: Node) => reads(f, v)) || (inside && values.some((v: Node) => reads(f, v, inside)))) return []
      return [`${f.name}:${f.line(n.start)}`]
    }),
  )
}

it('no page test asserts what it read of the page once, but where it says why', () => {
  const root = resolve(import.meta.dirname, '../..')
  const names = ['e2e', 'case'].flatMap(d => readdirSync(join(root, d)).filter(f => f.endsWith('.ts')).map(f => `${d}/${f}`))
  expect(names).toContain('e2e/agents.spec.ts')
  expect(readOnce(Object.fromEntries(names.map(n => [n, readFileSync(join(root, n), 'utf8')]))), 'use an assertion that retries, or say `// once: <why>` over it').toEqual([])
})

it('sees a read directly, through a variable and through a helper, and lets a retry and a mark pass', () => {
  const at = (body: string) => readOnce({ 'e2e/a.ts': `import { box } from './b'\n${body}`, 'e2e/b.ts': 'export const box = async (l: any) => { const b = await l.boundingBox(); return b }\nexport const list = (p: any) => p.locator("x")' })
  const red = ['e2e/a.ts:2']
  expect(at('expect(await rows.allTextContents()).toEqual([])')).toEqual(red)
  expect(at('expect.soft((await l.evaluate(f)).x).toBe(1)')).toEqual(red)
  expect(at('expect((await box(l)).y).toBe(1)')).toEqual(red)
  expect(at('const [n] = [await l.count()]; expect(n).toBe(1)')).toEqual(red)
  expect(at('let n; n = await l.count(); expect(n).toBe(1)')).toEqual(red)
  expect(at('const n = await l.count()\n// once: why\nexpect(n).toBe(1)')).toEqual([])
  expect(at('// once: why,\n// in two lines.\nconst n = await l.count()\nexpect(n).toBe(1)')).toEqual([])
  expect(at('// once:\nexpect(await l.count()).toBe(1)')).toEqual(['e2e/a.ts:3'])
  expect(at('await expect.poll(async () => { const n = await l.count(); return n }).toBe(1)')).toEqual([])
  expect(at('await expect(async () => { expect(await l.count()).toBe(1) }).toPass()')).toEqual([])
  expect(at('const id = await l.getAttribute("id"); await expect(page.locator(id)).not.toHaveText("x")')).toEqual([])
  expect(at('expect((await d.api.get("/x")).state).toBe("x")')).toEqual([])
  // The page's address is a read of it, a request's is not.
  expect(at('expect(new URL(other.url()).hash).toBe("")')).toEqual(red)
  expect(at('expect(new URL(request.url()).hash + route.request().url()).toBe("")')).toEqual([])
  // A retry over a value read before it compares the old one again and again.
  expect(at('const n = await l.count(); await expect(async () => { expect(n).toBe(3) }).toPass()')).toEqual(red)
  expect(at('const n = await l.count(); await expect.poll(() => n).toBe(3)')).toEqual(red)
  expect(at('const y = await l.count(); await expect.poll(async () => (await l.count()) - y).toBe(3)')).toEqual([])
})
