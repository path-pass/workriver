// A line's code for the page's tests and its idle measure: a line of the seed that names a
// repository and a branch, of an intent on this machine, and a git repository made for it at
// that repository's place under the run's own data directory (`<data>/repos/<project>/<name>`):
// the seed names repositories by their remote and clones none. Made with a fixed argument list,
// no shell; git's user configuration is not read.
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import type { Daemon } from './daemon'

interface Raw {
  id: string
  repository: string | null
  branch: string | null
  base: string | null
  state: string
}

export interface CodeLine {
  project: string
  intent: string
  line: string
  branch: string
  /** The repository's folder. */
  dir: string
}

/** The first open line with a repository and a branch, of an intent on this machine. */
export async function codeLine(d: Pick<Daemon, 'api'>, data: string): Promise<CodeLine> {
  const me = (await d.api.get<{ this: string }>('/api/machines')).this
  const projects = (await d.api.get<{ items: { id: string }[] }>('/api/projects')).items
  for (const p of projects) {
    const side = (await d.api.get<{ items: { id: string; machine: string | null }[] }>(`/api/projects/${p.id}/sidebar`)).items
    const repos = (await d.api.get<{ repositories: { id: string; name: string; source: { kind: string } }[] }>(`/api/projects/${p.id}`)).repositories
    for (const i of side.filter(x => x.machine === me)) {
      const lines = (await d.api.get<{ lines?: Raw[] }>(`/api/intents/${i.id}`)).lines ?? []
      const l = lines.find(x => x.state === 'open' && x.branch !== null && x.base === null && repos.find(r => r.id === x.repository)?.source.kind === 'remote')
      if (l) return { project: p.id, intent: i.id, line: l.id, branch: l.branch!, dir: join(data, 'repos', p.id, repos.find(r => r.id === l.repository)!.name) }
    }
  }
  throw new Error('the seed has no open line with a repository and a branch on this machine')
}

/** One file of the line's change with `n` lines, one of them `wide` characters long. */
const source = (n: number, wide: number, word: string) => Array.from({ length: n }, (_, k) => (k === 7 ? `const wide = '${'w'.repeat(wide)}'` : `export const ${word}${k} = ${k}`)).join('\n') + '\n'

/**
 * A file of `n` lines (`export const v<k> = <k>`, padded to `pad` characters), those at
 * `changed` (1-based) ending in "// now"; at most `most` bytes, which it is checked against.
 */
export function numbered(n: number, changed: number[], pad = 0, most = Infinity): string {
  const text = Array.from({ length: n }, (_, k) => `export const v${k + 1} = ${k + 1}`.padEnd(pad) + (changed.includes(k + 1) ? ' // now' : '')).join('\n') + '\n'
  if (Buffer.byteLength(text) > most) throw new Error(`a file of ${Buffer.byteLength(text)} bytes, over ${most}`)
  return text
}

/** The largest text the service reads whole (512 KiB), and a size src/mid.ts stays under (its two sides, 25,302 steps each, within a file's colouring: coloured whole). */
export const MOST_WHOLE = 512 * 1024
export const MOST_COLOURED = 128 * 1024
/** The changed lines of the files read whole in the tests (src/long.ts, src/mid.ts, src/big.ts). */
export const LONG = { lines: 600, changed: [3, 500] }
export const MID = { lines: 2_300, changed: [10, 2_200], pad: 54 }
export const BIG = { lines: 9_400, changed: [10, 9_300], pad: 54 }

/**
 * The line's repository: `main` with six files, and the line's branch on it with two commits:
 * a file changed through (a line of 400 characters in it); three changed at two lines each
 * (`src/long.ts`, 600 lines; `src/mid.ts`, just under 128 KiB, coloured whole; `src/big.ts`,
 * just under the 512 KiB read whole); one added, one deleted, a binary one changed. Made once:
 * a folder already there is kept as it is.
 */
export function makeRepository(c: CodeLine) {
  if (existsSync(c.dir)) return
  mkdirSync(c.dir, { recursive: true })
  const env = { ...process.env, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1', GIT_AUTHOR_NAME: 'someone', GIT_AUTHOR_EMAIL: 's@example.invalid', GIT_COMMITTER_NAME: 'someone', GIT_COMMITTER_EMAIL: 's@example.invalid', GIT_AUTHOR_DATE: '2026-12-01T10:00:00Z', GIT_COMMITTER_DATE: '2026-12-01T10:00:00Z' }
  const git = (...args: string[]) => execFileSync('git', args, { cwd: c.dir, env, stdio: 'ignore' })
  const put = (name: string, text: string | Buffer) => {
    mkdirSync(join(c.dir, name, '..'), { recursive: true })
    writeFileSync(join(c.dir, name), text)
  }
  git('init', '-q', '-b', 'main')
  put('src/app.ts', source(300, 10, 'old'))
  put('src/long.ts', numbered(LONG.lines, []))
  put('src/mid.ts', numbered(MID.lines, [], MID.pad))
  put('src/big.ts', numbered(BIG.lines, [], BIG.pad))
  put('docs/gone.md', 'bye\n')
  put('img.bin', Buffer.from([0, 1, 2, 3]))
  git('add', '-A')
  git('commit', '-q', '-m', 'the base')
  git('switch', '-q', '-c', c.branch)
  put('src/app.ts', source(300, 400, 'now'))
  put('src/new.ts', 'export const added = 1\n')
  put('src/long.ts', numbered(LONG.lines, LONG.changed))
  put('src/mid.ts', numbered(MID.lines, MID.changed, MID.pad, MOST_COLOURED))
  put('src/big.ts', numbered(BIG.lines, BIG.changed, BIG.pad, MOST_WHOLE))
  git('add', '-A')
  git('commit', '-q', '-m', 'the app now')
  git('rm', '-q', 'docs/gone.md')
  put('img.bin', Buffer.from([0, 1, 2, 4]))
  git('add', '-A')
  git('commit', '-q', '-m', 'a binary changed, a page gone')
  git('switch', '-q', 'main')
}
