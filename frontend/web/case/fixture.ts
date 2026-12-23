// The fixture of the product-path case (docs/design/next/product-path.md 2): its directory `T`,
// the repository, the stand-in found as `claude`, the two services of the release build, the
// user's terminal; and the end of everything it started.
import { execFileSync, spawn, type ChildProcess, type StdioOptions } from 'node:child_process'
import { closeSync, existsSync, mkdirSync, mkdtempSync, openSync, readFileSync, realpathSync, rmSync, writeFileSync, writeSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { createInterface } from 'node:readline'
import { endChild, freePort, held, locks } from '../e2e/daemon'

const ROOT = resolve(import.meta.dirname, '../../..')
const BINARY = process.env.WORKRIVER_PRODUCT ?? join(process.env.CARGO_TARGET_DIR ?? join(ROOT, 'target'), 'release', 'workriver')
/** The user's own service (services.md 10): never this run's. */
const PRODUCT_PORT = 47820
/** Where the stand-in holds (product-path.md 3). */
const HOLDS = ['teamlead', 'L1', 'M1', 'M2'] as const

/** One run of the case. Nothing is on the disk before `prepare`; `end` ends whatever there is. */
export class Case {
  T = ''
  port = 0
  /** All that a process of the case is given: nothing of the test's own environment. */
  private env: Record<string, string> = {}
  private readonly children = new Set<ChildProcess>()
  private limit = AbortSignal.abort('no step')
  private readonly released: number[] = []
  private ending = false

  private at(...p: string[]) {
    return join(this.T, ...p)
  }
  get data() {
    return this.at('data')
  }
  get notes() {
    return this.at('src', 'notes')
  }
  get claude() {
    return this.at('bin', 'claude')
  }

  /** A step begins: what it runs has until `ms` from now. */
  within(ms: number) {
    this.limit = AbortSignal.timeout(ms)
  }

  /** Step 1: the directory, the repository, the stand-in and a login shell, the holds, the port. */
  async prepare() {
    this.T = mkdtempSync(join(realpathSync('/tmp'), 'wr-case-'))
    // The login shell of section 2: it puts the stand-in first on PATH and reads no profile.
    this.env = { HOME: this.at('home'), TMPDIR: this.at('tmp'), PATH: '/usr/bin:/bin', SHELL: this.at('login') }
    for (const d of ['home', 'tmp', 'bin', 'holds', 'src', 'src/notes']) mkdirSync(this.at(d), { mode: 0o700 })
    writeFileSync(this.claude, `#!/bin/sh\nexec '${process.execPath}' '${join(import.meta.dirname, 'claude.ts')}' '${this.T}' "$@"\n`, { mode: 0o700 })
    writeFileSync(this.at('login'), `#!/bin/sh\nPATH='${this.at('bin')}:/usr/bin:/bin'\nexport PATH\nexec /bin/sh -c "$3"\n`, { mode: 0o700 })
    await this.run('mkfifo', ['-m', '600', ...HOLDS.map(h => this.at('holds', h))])
    await this.git('init', '-q', '-b', 'main')
    writeFileSync(join(this.notes, 'notes.txt'), 'one\n')
    await this.git('add', 'notes.txt')
    const day = '2026-01-01T00:00:00Z'
    const by = { GIT_AUTHOR_NAME: 'Case', GIT_AUTHOR_EMAIL: 'case@example.invalid', GIT_AUTHOR_DATE: day, GIT_COMMITTER_NAME: 'Case', GIT_COMMITTER_EMAIL: 'case@example.invalid', GIT_COMMITTER_DATE: day }
    await this.run('git', ['-C', this.notes, 'commit', '-q', '-m', 'Start notes'], by)
    do this.port = await freePort()
    while (this.port === PRODUCT_PORT)
  }

  /** Step 1's command, as typed. */
  init() {
    return this.run(BINARY, ['init', '--data', this.data, '--name', 'case-host', '--page-port', String(this.port)])
  }

  /** Both services at once: neither waits for the other. The page's says when it listens. */
  serve() {
    return Promise.all([this.service('machine'), this.service('serve', `serving on 127.0.0.1:${this.port}`)])
  }

  /** The user's terminal: a pseudo-terminal on which each prompt is answered; what it showed. */
  account(name: string, password: string) {
    return this.run('python3', ['-I', '-c', TERMINAL, password, BINARY, 'account', 'password', name, '--data', this.data])
  }

  async git(...args: string[]) {
    return (await this.run('git', ['-C', this.notes, ...args])).trim()
  }

  /** Lets the stand-in go on from a hold: one byte, kept in the pipe until it is read. Opened for both ways, a pipe is not waited for: a stand-in that never comes fails the step, and holds nobody up. */
  release(hold: (typeof HOLDS)[number]) {
    const pipe = openSync(this.at('holds', hold), 'r+')
    this.released.push(pipe)
    writeSync(pipe, '.')
  }

  logs() {
    return ['serve.log', 'machine.log', 'claude.log'].map(name => ({ name, path: this.at(name) })).filter(l => existsSync(l.path))
  }

  private spawn(file: string, args: string[], stdio: StdioOptions, env = {}) {
    if (this.ending) throw new Error(`the case has ended: ${file} is not started`)
    const child = spawn(file, args, { env: { ...this.env, ...env }, cwd: this.T, stdio })
    this.children.add(child)
    child.once('close', () => this.children.delete(child))
    return child
  }

  /** Runs a command to its end and gives what it printed. At the step's limit it is ended, and the run fails once it is gone. */
  private run(file: string, args: string[], env = {}) {
    const limit = this.limit
    limit.throwIfAborted()
    return new Promise<string>((ok, fail) => {
      const child = this.spawn(file, args, ['ignore', 'pipe', 'pipe'], env)
      let printed = ''
      let errors = ''
      child.stdout!.setEncoding('utf8').on('data', s => (printed += s))
      child.stderr!.setEncoding('utf8').on('data', s => (errors += s))
      const end = () => void endChild(child)
      limit.addEventListener('abort', end, { once: true })
      child.once('error', fail)
      child.once('close', (code, signal) => {
        limit.removeEventListener('abort', end)
        const said = `${file} ${args[0]}: ${limit.aborted ? "ended at the step's limit" : `ended (${code ?? signal})`}\n${printed}${errors}`
        if (limit.aborted || code !== 0) fail(new Error(said))
        else ok(printed)
      })
    })
  }

  /** Starts a service; its output goes to `T/<name>.log`. Done with its start, or with the first line that is `said`. */
  private service(name: 'serve' | 'machine', said?: string) {
    return new Promise<void>((ok, fail) => {
      const log = openSync(this.at(`${name}.log`), 'a')
      const child = this.spawn(BINARY, [name, '--data', this.data], ['ignore', said === undefined ? log : 'pipe', log])
      child.once('error', fail)
      child.once('close', (code, signal) => {
        closeSync(log)
        fail(new Error(`${name} ended (${code ?? signal})`))
      })
      if (said === undefined) child.once('spawn', ok)
      else createInterface({ input: child.stdout! }).on('line', line => line === said && ok())
    })
  }

  /** Ends the test's own children, then the agents' sidecars (which end their harnesses), and removes `T`; with anything left, `T` is kept and all of it is named. */
  async end() {
    this.ending = true
    if (this.T === '') return
    await Promise.all([...this.children].map(endChild))
    this.released.splice(0).forEach(pipe => closeSync(pipe))
    const left = await this.endSidecars()
    const running = execFileSync('ps', ['-axo', 'pid=,command='], { env: this.env, encoding: 'utf8', timeout: 5_000 }).split('\n')
    left.push(...running.filter(l => l.includes(this.T)))
    if (left.length > 0) throw new Error(`not all is ended; ${this.T} is kept:\n${left.join('\n')}`)
    rmSync(this.T, { recursive: true, force: true })
  }

  /**
   * SIGTERM to each sidecar of this run's data: the process its held lock names, by pid and
   * start, read again each time. The services are gone, so none is started any more; one that
   * was just started may hold its lock and not have written who it is yet. What is still held
   * after 15 s, and why.
   */
  private async endSidecars() {
    const sent = new Set<string>()
    const until = Date.now() + 15_000
    for (;;) {
      const left = locks(this.data).flatMap(lock => {
        const why = this.endHolder(lock, sent)
        return why === null ? [] : [`${lock}: ${why}`]
      })
      if (left.length === 0 || Date.now() > until) return left
      await new Promise(r => setTimeout(r, 100))
    }
  }

  /** Null once `lock` is free; else why it is not. */
  private endHolder(lock: string, sent: Set<string>): string | null {
    try {
      if (!held(lock, { env: this.env, timeout: 5_000 })) return null
      const holder = readFileSync(lock, 'utf8')
      const { pid, start } = JSON.parse(holder) as { pid: number; start: number }
      if (sent.has(holder)) return `process ${pid} was told to end`
      if (!this.sameStart(pid, start)) return `held, and process ${pid}, which it names, is another or gone`
      process.kill(pid, 'SIGTERM')
      sent.add(holder)
      return `process ${pid} was told to end`
    } catch (e) {
      return `held, and its holder cannot be told: ${(e as Error).message}`
    }
  }

  /** Whether process `pid` started at `start`, the holder's microseconds; on macOS to the second, which is all `ps` says. */
  private sameStart(pid: number, start: number): boolean {
    if (process.platform === 'linux') {
      if (!existsSync(`/proc/${pid}/stat`)) return false
      const ticks = Number(readFileSync(`/proc/${pid}/stat`, 'utf8').split(') ').pop()!.split(' ')[19])
      return Math.floor((ticks * 1_000_000) / 100) === start
    }
    const all = execFileSync('ps', ['-axo', 'pid=,lstart='], { env: { ...this.env, LC_ALL: 'C' }, encoding: 'utf8', timeout: 5_000 })
    const said = new RegExp(`^ *${pid} (.+)$`, 'm').exec(all)?.[1]
    return said !== undefined && Date.parse(said) / 1000 === Math.floor(start / 1_000_000)
  }
}

/**
 * Runs its arguments after the password on a terminal of their own, and ends as they do. Told
 * to end (SIGTERM), it ends and reaps that command first.
 */
const TERMINAL = `
import os, pty, signal, sys
pid = 0
def end(*_):
    if pid:
        os.kill(pid, signal.SIGKILL)
        os.waitpid(pid, 0)
    os._exit(1)
signal.signal(signal.SIGTERM, end)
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
