// What next.html reaches (page.md 21.4, 21.7): the new page's own folder and what both pages
// share, never a module of the old page; and the old page's mock switch reaches nothing of it.
import { describe, expect, it } from 'vitest'
import html from '../../next.html?raw'

/** Every source file's text, by its path from the web folder (`/src/…`). */
const FILES = import.meta.glob<string>('/src/**/*.{ts,tsx,css}', { query: '?raw', import: 'default', eager: true })

const dirname = (p: string) => p.slice(0, p.lastIndexOf('/'))
/** `rel` from the folder `dir`, both from the web folder. */
function resolve(dir: string, rel: string): string {
  const out = dir.split('/')
  for (const seg of rel.split('/')) {
    if (seg === '..') out.pop()
    else if (seg !== '.') out.push(seg)
  }
  return out.join('/')
}

/** The page's entry: the module next.html loads. */
function entry(): string {
  const m = /<script[^>]*type="module"[^>]*src="(\/src\/[^"]+)"/.exec(html)
  if (!m) throw new Error('next.html loads no module')
  return m[1]!
}

/** The modules a file imports at run time (`import type` and `export type` carry nothing). */
function imports(file: string): string[] {
  const text = FILES[file]!.replace(/\/\*[\s\S]*?\*\//g, '').replace(/^\s*\/\/.*$/gm, '')
  const out: string[] = []
  const re = /(?:^|[;\n])\s*(import|export)\s+(type\s+)?(?:[^'"`;]*?\s+from\s+)?['"]([^'"]+)['"]|import\(\s*['"]([^'"]+)['"]\s*\)/g
  for (const m of text.matchAll(re)) {
    if (m[4]) out.push(m[4])
    else if (!m[2] && m[3]) {
      // `import { type A, type B } from` carries nothing either.
      const clause = /\{([^}]*)\}/.exec(m[0])
      if (clause && !/\*|\w+\s*,\s*\{/.test(m[0]) && clause[1]!.split(',').every(s => /^\s*type\s/.test(s) || !s.trim()) && !/import\s+\w+\s*,/.test(m[0])) continue
      out.push(m[3])
    }
  }
  return out
}

function resolveSpec(from: string, spec: string): string | null {
  let base: string
  if (spec.startsWith('@/')) base = `/src/${spec.slice(2)}`
  else if (spec.startsWith('.')) base = resolve(dirname(from), spec)
  else return null // a package
  base = base.replace(/\?.*$/, '')
  for (const c of [base, `${base}.ts`, `${base}.tsx`, `${base}/index.ts`, `${base}/index.tsx`]) {
    if (c in FILES) return c
  }
  throw new Error(`${from} imports ${spec}, which is not there`)
}

/** Every file reachable from the entry, by run-time imports (and the dictionaries' glob). */
function reachable(): Set<string> {
  const seen = new Set<string>()
  const todo = [entry()]
  while (todo.length) {
    const f = todo.pop()!
    if (seen.has(f)) continue
    seen.add(f)
    if (!/\.(ts|tsx)$/.test(f)) continue
    for (const spec of imports(f)) {
      const r = resolveSpec(f, spec)
      if (r) todo.push(r)
    }
  }
  return new Set([...seen].map(f => f.slice('/src/'.length)))
}

/** What the new page may reach outside src/next/: what both pages share (page.md 21.4). */
const SHARED = [
  /^i18n\//,
  /^ui\//,
  /^lib\//,
  /^session\//,
  /^content\//,
  /^attachments\//,
  /^theme\.ts$/,
  /^index\.css$/,
  /^code\/(files|load|select)\.ts$/,
  /^code\/FileDiff\.tsx$/,
  /^agents\/Mark\.tsx$/,
  /^attention\/(sound|notice)\.ts$/,
  /^machines\/format\.tsx$/,
  /^api\/http\.ts$/,
]

describe('next.html', () => {
  it('nothing_reachable_from_next_html_is_of_the_old_page', () => {
    const all = reachable()
    expect(all.has('next/main.tsx')).toBe(true)
    expect(all.has('next/projects/Column.tsx')).toBe(true)
    const old = [...all].filter(f => !f.startsWith('next/') && !SHARED.some(r => r.test(f)))
    expect(old).toEqual([])
    // And by name: the workspace, the sample data, the old app.
    expect([...all].filter(f => /^(workspace|mock|app|planning|work|conversations|commands)\//.test(f))).toEqual([])
  })

  it('the_mock_switch_changes_nothing_there', () => {
    // The old page's switch is VITE_MOCK (its sample data under mock/): nothing the new page
    // runs reads it, so a build with it on is the same page.
    for (const f of reachable()) {
      if (!/\.(ts|tsx)$/.test(f)) continue
      const text = FILES[`/src/${f}`]!
      expect(text, f).not.toMatch(/VITE_MOCK|['"]@\/mock|\/mock\//)
    }
  })
})
