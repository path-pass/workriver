// The reader's one rule (patch.ts) on git's own patches: for files of hostile text and changes of
// every kind git writes lines about, both views that read a patch (an output's diff, the code
// view's rows) show every line of both sides of the change and git's lines about each file, or
// show the patch as plain text; never a part of it left out. The cases follow the review's
// probes: lines that look like a patch's structure, CR and CRLF, separators and direction marks,
// blank lines, a missing final newline; a rename, a copy, a mode, a binary file, a type change,
// and names git quotes.
import { spawnSync } from 'node:child_process'
import { chmodSync, mkdirSync, mkdtempSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterAll, afterEach, beforeEach, describe, expect, it } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { visible } from '@/content/visible'
import { Diff } from '../agents/output/Diff'
import { fileRows, viewOf } from '../code/rows'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

// git alone, none of the machine's settings: a setting could change what git writes.
const ENV = { ...process.env, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1', GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@localhost', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@localhost' }
const dir = mkdtempSync(join(tmpdir(), 'patch-'))
afterAll(() => rmSync(dir, { recursive: true, force: true }))
const git = (cwd: string, ...args: string[]) => {
  const r = spawnSync('git', args, { cwd, env: ENV, encoding: 'utf8', maxBuffer: 1 << 26 })
  if (r.error || (r.status !== 0 && r.status !== 1)) throw new Error(`git ${args.join(' ')}: ${r.stderr}`)
  return r.stdout
}

const linesOf = (s: string) => {
  const l = s.split('\n')
  if (l.at(-1) === '') l.pop()
  return l
}

let host: HTMLDivElement
let root: Root
beforeEach(() => {
  host = document.createElement('div')
  document.body.appendChild(host)
  root = createRoot(host)
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

/** The output's diff of `patch`: its files' names, git's lines about them, its lines; or its plain text. */
async function drawn(patch: string) {
  await act(async () => root.render(<Diff text={patch} />))
  const plain = host.querySelector('[data-plain]')
  if (plain) return { plain: plain.textContent! }
  const all = (q: string) => [...host.querySelectorAll(q)].map(x => x.textContent!)
  const lines = [...host.querySelectorAll('[data-line]')].map(x => ({ type: x.getAttribute('data-line')!, text: x.textContent!.slice(1) }))
  // Each line and git's line about a missing newline after it, in the order drawn.
  const rows = [...host.querySelectorAll('[data-line], [data-no-newline]')].map(x =>
    x.hasAttribute('data-line') ? { type: x.getAttribute('data-line')!, text: x.textContent!.slice(1) } : { type: x.getAttribute('data-no-newline')!, eol: true },
  )
  return { names: all('[data-diff-file]'), heads: all('[data-diff-head]'), lines, rows }
}

/**
 * One side of a change as its rows give it, whole: its lines (context and removed for the old
 * side, context and added for the new), each ended by a line feed but one git says has none.
 */
function side(rows: { type: string; text?: string; eol?: boolean }[], drop: string): string {
  let out = ''
  let open = false
  for (const r of rows) {
    if (r.type === drop) continue
    if (r.eol) {
      expect(open).toBe(true)
      out = out.slice(0, -1)
      open = false
      continue
    }
    out += r.text! + '\n'
    open = true
  }
  return out
}

// A small seeded generator: the same cases on every run.
let seed = 5231
const rand = (n: number) => (seed = (Math.imul(1664525, seed) + 1013904223) >>> 0) % n
const POOL = ['', 'a', '--- test', '+++ test', 'diff --git x', '@@ -1 +1 @@', '\\ No newline at end of file', 'old mode 100644', 'Binary files a and b differ', 'a\rb', 'a\r', 'x y', 'x‮y', '  ', '`']
const text = () => Array.from({ length: rand(24) + 1 }, () => POOL[rand(POOL.length)]).join('\n') + (rand(3) ? '\n' : '')

describe('git’s patch of hostile text: every line of both files is drawn, in both views', () => {
  const pairs = [['x', 'x\n'], ...Array.from({ length: 40 }, () => [text(), text()])]
  const patchOf = (a: string, b: string) => {
    writeFileSync(join(dir, 'old'), a)
    writeFileSync(join(dir, 'new'), b)
    return git(dir, 'diff', '--no-index', '--no-color', '-U100000', 'old', 'new')
  }

  it('redraws both files when its patch changes in place', async () => {
    await drawn(patchOf(pairs[1]![0]!, pairs[1]![1]!))
    const [a, b] = pairs[2]!
    const d = await drawn(patchOf(a!, b!))
    expect(side(d.rows!, 'insert')).toBe(visible(a!))
    expect(side(d.rows!, 'delete')).toBe(visible(b!))
  })

  it.each(pairs)('pair %# read whole by git (one hunk of every line)', async (a, b) => {
    const patch = patchOf(a, b)
    const d = await drawn(patch)
    expect(d.plain).toBeUndefined()
    expect(d.names).toEqual(['old → new'])
    // Both files whole, their final line feed or its absence included.
    expect(side(d.rows!, 'insert')).toBe(visible(a))
    expect(side(d.rows!, 'delete')).toBe(visible(b))
    const rows = fileRows(viewOf({ path: 'old', status: 'M', add: 0, del: 0, omitted: false, patch }), 0, undefined, null).flatMap((r): { type: string; text?: string; eol?: boolean }[] =>
      r.kind === 'line' ? [{ type: r.type, text: r.text }] : r.kind === 'eol' ? [{ type: r.type, eol: true }] : [],
    )
    expect(side(rows, 'insert')).toBe(a)
    expect(side(rows, 'delete')).toBe(b)
  })
})

describe('git’s lines about a file and the names it quotes: drawn, never left out', () => {
  // Names git quotes (a tab, a quote, a backslash, a line feed, non-ASCII with quotePath on) and
  // ones it does not (a space, " b/" inside a name).
  const NAMES = ['plain.txt', 'tab\t日.txt', 'sp ace b/x.txt', 'q"uo\\te.txt', 'nl\nname.txt']

  it.each([['on'], ['off']])('every kind of change, core.quotePath %s', async quote => {
    const repo = mkdtempSync(join(dir, 'repo-'))
    git(repo, 'init', '-q')
    mkdirSync(join(repo, 'sp ace b'))
    for (const [k, name] of NAMES.entries()) {
      writeFileSync(join(repo, name), `line ${k}\n`)
      writeFileSync(join(repo, `moved ${k}`), `same ${k}\n`.repeat(5))
    }
    writeFileSync(join(repo, 'bin'), 'a\0b')
    writeFileSync(join(repo, 'kind'), 'a file\n')
    writeFileSync(join(repo, 'gone'), 'bye\n')
    writeFileSync(join(repo, 'copied'), 'copy me\n'.repeat(5))
    git(repo, 'add', '-A')
    git(repo, 'commit', '-qm', 'base')
    for (const [k, name] of NAMES.entries()) {
      // A mode with an edit, and a rename (pure for even k, with an edit for odd) to a name quoted alike.
      writeFileSync(join(repo, name), `line ${k} changed\n`)
      chmodSync(join(repo, name), 0o755)
      unlinkSync(join(repo, `moved ${k}`))
      writeFileSync(join(repo, `${name}.moved`), `same ${k}\n`.repeat(5) + (k % 2 ? 'edit\n' : ''))
    }
    writeFileSync(join(repo, 'bin'), 'c\0d')
    unlinkSync(join(repo, 'kind'))
    symlinkSync('a target', join(repo, 'kind'))
    unlinkSync(join(repo, 'gone'))
    writeFileSync(join(repo, 'copy of copied'), 'copy me\n'.repeat(5))
    writeFileSync(join(repo, 'empty'), '')
    git(repo, 'add', '-A')
    const patch = git(repo, '-c', `core.quotePath=${quote === 'on'}`, 'diff', '--cached', '--no-color', '-M', '-C', '--find-copies-harder')
    const d = await drawn(patch)
    expect(d.plain).toBeUndefined()
    // Every line git writes about a file but its start, index, ---/+++ and hunks is drawn as written.
    const about = linesOf(patch).filter(l => !/^(diff --git |index |--- |\+\+\+ |@@|[ +\-\\])/.test(l))
    expect(about.length).toBeGreaterThan(20)
    expect(d.heads).toEqual(about.map(visible))
    // Each file under its names as they are; a type change is two sections of one name.
    const want = [
      ...NAMES.flatMap(n => [n, `${n}.moved`]),
      'bin',
      'copy of copied',
      'empty',
      'gone',
      'kind',
      ...NAMES.map((_, k) => `moved ${k}`),
    ]
    const names = d.names!.flatMap(n => n.split(' → '))
    expect(new Set(names)).toEqual(new Set(want.map(visible).concat('copied')))
    expect(d.lines!.map(l => l.text)).toEqual(expect.arrayContaining(['a target', 'a file', 'bye', 'edit', ...NAMES.map((_, k) => `line ${k} changed`)]))
  })
})
