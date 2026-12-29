// A line's code for the page's tests and its idle measure: a line of the seed that names a
// repository and a branch, of an intent on this machine, and a git repository made for it at
// that repository's place under the run's own data directory (`<data>/repos/<project>/<name>`):
// the seed names repositories by their remote and clones none. **Made before the services start**
// (daemon.ts, `before`): the line's machine looks at a repository when it is given its lines, and
// then at a turn's end or minutes later. Made with a fixed argument list, no shell; git's user
// configuration is not read.
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import type { LineCode } from '../src/next/api/wire'
import type { Daemon } from './daemon'

export interface CodeLine {
  project: string
  intent: string
  line: string
  branch: string
  /** The repository's folder. */
  dir: string
}

/** The first open line of an intent on this machine, with no base and a repository to clone: the store in `data` is only read, served or not. */
export function codeLine(data: string): CodeLine {
  const db = new DatabaseSync(join(data, 'workriver.sqlite'), { readOnly: true })
  try {
    const found = db.prepare(`
      SELECT intent.project_id AS project, intent.id AS intent, line.id AS line, line.branch, repository.name
      FROM line JOIN intent ON intent.id = line.intent_id JOIN machine ON machine.id = intent.machine_id JOIN repository ON repository.id = line.repository_id
      WHERE machine.local = 1 AND line.state = 'open' AND line.branch IS NOT NULL AND line.base IS NULL AND repository.source_kind = 'remote'
        AND NOT EXISTS (SELECT 1 FROM line AS before WHERE before.intent_id = line.intent_id AND before.no < line.no
          AND before.state = 'open' AND before.repository_id IS NOT NULL AND before.branch IS NOT NULL)
      ORDER BY intent.project_id, intent.no LIMIT 1`).get() as (Omit<CodeLine, 'dir'> & { name: string }) | undefined
    if (!found) throw new Error('the seed has no open line with a repository and a branch on this machine')
    const { name, ...c } = found
    return { ...c, dir: join(data, 'repos', c.project, name) }
  } finally {
    db.close()
  }
}

/** Waits until the line's code is in the data service's copy: its machine looks when it is given its lines, and pushes. */
export async function copied(d: Pick<Daemon, 'api'>, c: CodeLine) {
  const until = Date.now() + 30_000
  for (;;) {
    const { copy, failed } = await d.api.get<LineCode>(`/api/lines/${c.line}/code`)
    if (copy.state === 'held') return
    if (Date.now() > until) throw new Error(`no code was copied: ${JSON.stringify({ copy, failed })}`)
    await new Promise(ok => setTimeout(ok, 100))
  }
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

/** The largest text the service reads whole (512 KiB), and the size src/mid.ts stays under (a file of the middle size). */
export const MOST_WHOLE = 512 * 1024
export const MOST_MID = 128 * 1024
/** The changed lines of the files read whole in the tests (src/long.ts, src/mid.ts, src/big.ts). */
export const LONG = { lines: 600, changed: [3, 500] }
export const MID = { lines: 2_300, changed: [10, 2_200], pad: 54 }
export const BIG = { lines: 9_400, changed: [10, 9_300], pad: 54 }

/** Git in the line's repository, as someone, by no configuration of the account's. */
const gitIn = (c: CodeLine) => {
  const env = { ...process.env, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1', GIT_AUTHOR_NAME: 'someone', GIT_AUTHOR_EMAIL: 's@example.invalid', GIT_COMMITTER_NAME: 'someone', GIT_COMMITTER_EMAIL: 's@example.invalid', GIT_AUTHOR_DATE: '2026-12-01T10:00:00Z', GIT_COMMITTER_DATE: '2026-12-01T10:00:00Z' }
  return (...args: string[]) => execFileSync('git', args, { cwd: c.dir, env, stdio: ['ignore', 'pipe', 'ignore'], encoding: 'utf8' }).trim()
}

/** One more commit on the line's branch: the file `name`, new, with `text`; its id. Its machine sees it when it next looks. */
export function commitMore(c: CodeLine, name: string, text: string) {
  const git = gitIn(c)
  git('switch', '-q', c.branch)
  writeFileSync(join(c.dir, name), text)
  git('add', '-A')
  git('commit', '-q', '-m', `${name} added`)
  git('switch', '-q', 'main')
  return git('rev-parse', c.branch)
}

/**
 * The line's repository: `main` with six files, and the line's branch on it with two commits:
 * a file changed through (a line of 400 characters in it); three changed at two lines each
 * (`src/long.ts`, 600 lines; `src/mid.ts`, just under 128 KiB; `src/big.ts`,
 * just under the 512 KiB read whole); one added, one deleted, a binary one changed. Made once:
 * a folder already there is kept as it is.
 */
export function makeRepository(data: string) {
  const c = codeLine(data)
  if (existsSync(c.dir)) return
  mkdirSync(c.dir, { recursive: true })
  const git = gitIn(c)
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
  put('src/mid.ts', numbered(MID.lines, MID.changed, MID.pad, MOST_MID))
  put('src/big.ts', numbered(BIG.lines, BIG.changed, BIG.pad, MOST_WHOLE))
  git('add', '-A')
  git('commit', '-q', '-m', 'the app now')
  git('rm', '-q', 'docs/gone.md')
  put('img.bin', Buffer.from([0, 1, 2, 4]))
  git('add', '-A')
  git('commit', '-q', '-m', 'a binary changed, a page gone')
  git('switch', '-q', 'main')
}
