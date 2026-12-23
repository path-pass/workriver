// The fixture of the product-path case (docs/design/next/product-path.md 2): its directory `T`,
// the repository, the stand-in found as `claude`, the two services of the release build, the
// user's terminal; and the end of everything it started.
import { execFileSync, spawn, type ChildProcess } from 'node:child_process'
import { closeSync, existsSync, mkdirSync, mkdtempSync, openSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { writeFile } from 'node:fs/promises'
import { join, resolve } from 'node:path'
import { createInterface } from 'node:readline'
import { endChild, freePort, held, locks } from '../e2e/daemon'

const ROOT = resolve(import.meta.dirname, '../../..')
const BINARY = process.env.WORKRIVER_PRODUCT ?? join(process.env.CARGO_TARGET_DIR ?? join(ROOT, 'target'), 'release', 'workriver')
/** The user's own service (services.md 10): never this run's. */
const PRODUCT_PORT = 47820
/** Where the stand-in holds (product-path.md 3). */
const HOLDS = ['teamlead', 'L1', 'M1', 'M2'] as const

export type Case = Awaited<ReturnType<typeof makeCase>>

export async function makeCase() {
  const T = mkdtempSync(join(realpathSync('/tmp'), 'wr-case-'))
  const at = (...p: string[]) => join(T, ...p)
  const data = at('data')
  const notes = at('src', 'notes')
  for (const d of ['home', 'tmp', 'bin', 'holds', 'src', 'src/notes']) mkdirSync(at(d), { mode: 0o700 })

  // The stand-in, and a login shell that puts it first on PATH and reads no profile.
  writeFileSync(at('bin', 'claude'), `#!/bin/sh\nexec '${process.execPath}' '${join(import.meta.dirname, 'claude.ts')}' '${T}' "$@"\n`, { mode: 0o700 })
  writeFileSync(at('login'), `#!/bin/sh\nPATH='${at('bin')}:/usr/bin:/bin'\nexport PATH\nexec /bin/sh -c "$3"\n`, { mode: 0o700 })
  for (const h of HOLDS) execFileSync('mkfifo', ['-m', '600', at('holds', h)])

  // Nothing of the test's own environment reaches what it starts.
  const env = { HOME: at('home'), TMPDIR: at('tmp'), PATH: '/usr/bin:/bin', SHELL: at('login') }
  const git = (...args: string[]) => execFileSync('git', ['-C', notes, ...args], { env, encoding: 'utf8' }).trim()
  git('init', '-q', '-b', 'main')
  writeFileSync(join(notes, 'notes.txt'), 'one\n')
  git('add', 'notes.txt')
  const day = '2026-01-01T00:00:00Z'
  const by = { GIT_AUTHOR_NAME: 'Case', GIT_AUTHOR_EMAIL: 'case@example.invalid', GIT_AUTHOR_DATE: day, GIT_COMMITTER_NAME: 'Case', GIT_COMMITTER_EMAIL: 'case@example.invalid', GIT_COMMITTER_DATE: day }
  execFileSync('git', ['-C', notes, 'commit', '-q', '-m', 'Start notes'], { env: { ...env, ...by } })

  let port = await freePort()
  while (port === PRODUCT_PORT) port = await freePort()
  const services: ChildProcess[] = []

  /** Starts a service; its output goes to `T/<name>.log`. The first line `said` matches, once it is printed. */
  const service = (name: 'serve' | 'machine', said?: string) =>
    new Promise<void>((ok, fail) => {
      const log = openSync(at(`${name}.log`), 'a')
      const child = spawn(BINARY, [name, '--data', data], { env, cwd: T, stdio: ['ignore', said === undefined ? log : 'pipe', log] })
      services.push(child)
      child.once('error', fail)
      child.once('close', (code, signal) => {
        closeSync(log)
        fail(new Error(`${name} ended (${code ?? signal})`))
      })
      if (said === undefined) child.once('spawn', ok)
      else createInterface({ input: child.stdout! }).on('line', line => line === said && ok())
    })

  return {
    T,
    data,
    notes,
    port,
    claude: at('bin', 'claude'),
    git,
    /** Step 1's command, as typed. */
    init: () => execFileSync(BINARY, ['init', '--data', data, '--name', 'case-host', '--page-port', String(port)], { env, cwd: T, encoding: 'utf8' }),
    /** Both services at once: neither waits for the other. The page's says when it listens. */
    serve: () => Promise.all([service('machine'), service('serve', `serving on 127.0.0.1:${port}`)]),
    /** The user's terminal: a pseudo-terminal on which each prompt is answered; what it showed. */
    account: (name: string, password: string) =>
      execFileSync('python3', ['-I', '-c', TERMINAL, password, BINARY, 'account', 'password', name, '--data', data], { env, cwd: T, encoding: 'utf8' }),
    /** Lets the stand-in go on from a hold: the write ends once it has read. */
    release: (hold: (typeof HOLDS)[number]) => writeFile(at('holds', hold), ''),
    logs: () => ['serve.log', 'machine.log', 'claude.log'].map(name => ({ name, path: at(name) })).filter(l => existsSync(l.path)),
    /** Ends the services, then the agents' sidecars (which end their harnesses), and removes `T`. */
    end: async () => {
      await Promise.all(services.map(endChild))
      await endSidecars(data)
      const left = execFileSync('ps', ['-axo', 'pid=,command='], { encoding: 'utf8' }).split('\n').filter(l => l.includes(T))
      if (left.length > 0) throw new Error(`still running; ${T} is kept:\n${left.join('\n')}`)
      rmSync(T, { recursive: true, force: true })
    },
  }
}

/** Runs its arguments after the password on a terminal of their own, and ends as they do. */
const TERMINAL = `
import os, pty, sys
pid, fd = pty.fork()
if pid == 0:
    os.execv(sys.argv[2], sys.argv[2:])
shown = b''
answered = 0
while True:
    try:
        got = os.read(fd, 4096)
    except OSError:
        break
    if not got:
        break
    shown += got
    while answered < shown.lower().count(b'password: '):
        os.write(fd, sys.argv[1].encode() + b'\\n')
        answered += 1
print(shown.decode())
sys.exit(os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1]))
`

/**
 * SIGTERM to each sidecar of this run's data: the process its held lock names, by pid and start.
 * The services are gone, so none is started any more.
 */
async function endSidecars(data: string) {
  const sent = new Set<string>()
  const until = Date.now() + 15_000
  for (;;) {
    const left = locks(data).filter(held)
    if (left.length === 0) return
    if (Date.now() > until) throw new Error(`sidecars still running; ${data} is kept:\n${left.join('\n')}`)
    for (const lock of left) {
      if (sent.has(lock)) continue
      const { pid, start } = JSON.parse(readFileSync(lock, 'utf8')) as { pid: number; start: number }
      if (!sameStart(pid, start)) continue
      process.kill(pid, 'SIGTERM')
      sent.add(lock)
    }
    await new Promise(r => setTimeout(r, 100))
  }
}

/** Whether process `pid` started at `start`, the holder's microseconds; on macOS to the second, which is all `ps` says. */
function sameStart(pid: number, start: number): boolean {
  try {
    if (process.platform === 'linux') {
      const ticks = Number(readFileSync(`/proc/${pid}/stat`, 'utf8').split(') ').pop()!.split(' ')[19])
      return Math.floor((ticks * 1_000_000) / 100) === start
    }
    const said = execFileSync('ps', ['-o', 'lstart=', '-p', String(pid)], { env: { LC_ALL: 'C', PATH: '/bin:/usr/bin' }, encoding: 'utf8' })
    return Date.parse(said) / 1000 === Math.floor(start / 1_000_000)
  } catch {
    return false // it is not there any more
  }
}
