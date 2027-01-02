// A daemon of made-up data for the page's tests: the development binary `workriver-next`
// (built with `cargo build -p workriver --features dev --bin workriver-next`, after
// `pnpm build`, since it serves the build it embeds), seeded into a new temporary directory,
// with a temporary HOME, on a port the system gives. Never the user's own data or service.
//
// Every temporary directory is under one parent in the repository's target/ (TEMP, or
// WORKRIVER_E2E_TMP). A run owns what it started, and holds it (`served`): the directory from
// before its daemon starts; whatever the daemon started (the daemon, its agents' hosts, which
// end their harnesses) ends with `stop`, which waits for each to exit before its directory is
// let go. A start that throws ends its own process alone, before the throw.
import { execFileSync, spawn, spawnSync, type ChildProcess } from 'node:child_process'
import { once } from 'node:events'
import { chmodSync, closeSync, mkdirSync, mkdtempSync, openSync, readdirSync, readFileSync, rmSync, writeFileSync, writeSync } from 'node:fs'
import { randomBytes } from 'node:crypto'
import { request } from 'node:http'
import { connect, createServer, type Socket } from 'node:net'
import { join, resolve } from 'node:path'
import { createInterface } from 'node:readline'
import type { Page } from '@playwright/test'

const ROOT = resolve(import.meta.dirname, '../../..')
export const BINARY = process.env.WORKRIVER_NEXT ?? join(process.env.CARGO_TARGET_DIR ?? join(ROOT, 'target'), 'debug', 'workriver-next')
/** The one parent of the tests' temporary directories. */
export const TEMP = process.env.WORKRIVER_E2E_TMP ?? join(ROOT, 'target', 'e2e-tmp')

/** A new temporary directory under TEMP, for this account alone. */
function temporary(prefix: string): string {
  mkdirSync(TEMP, { recursive: true })
  const dir = mkdtempSync(join(TEMP, prefix))
  chmodSync(dir, 0o700)
  return dir
}

/** A port the system gives now. */
export function freePort(): Promise<number> {
  return new Promise((ok, fail) => {
    const s = createServer()
    s.unref()
    s.on('error', fail)
    s.listen(0, '127.0.0.1', () => {
      const a = s.address()
      s.close(() => (typeof a === 'object' && a ? ok(a.port) : fail(new Error('no port'))))
    })
  })
}

export type Profile = 'demo' | 'small' | 'empty'

export interface Daemon {
  dir: string
  data: string
  /** The always-on machine service's directory: `data`, unless started `apart`. */
  machineAt: string
  port: number
  origin: string
  account: { name: string; password: string }
  /** When its present run was started. */
  readonly startedAt: number
  restart(): Promise<void>
  /** The data service alone is ended, `meanwhile` runs, and it is started again; the machine services run on. */
  bounce(meanwhile?: () => void | Promise<void>): Promise<void>
  stop(): Promise<void>
  /** The API as the user, with a session of its own (for what the test sets up or checks). */
  api: Api
  /** Rejects when one of its services ends unasked. */
  readonly exited: Promise<never>
}

/** This process's daemons, each until it is stopped. */
export const live = new Set<Daemon>()

/** The instance locks of `data`'s agents (`<data>/agents/<id>/lock`): an agent is a folder
 *  there; a file beside them (the machine's record of its hosts, `machine.sqlite`) is none. */
export function locks(data: string): string[] {
  const dir = join(data, 'agents')
  let ids: string[]
  try {
    ids = readdirSync(dir, { withFileTypes: true })
      .filter(e => e.isDirectory())
      .map(e => e.name)
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code === 'ENOENT') return [] // no agent ever started
    throw e
  }
  return ids.map(id => join(dir, id, 'lock'))
}

/**
 * Whether `lock` is held now: tried for real, as a host takes it (flock, exclusive, without
 * waiting), by a short perl that lets it go at once; whatever is written in it does not count.
 * A lock that is not there is not held; a try that cannot be made throws. `options`: the perl's
 * environment and time, when they are not this process's own.
 */
export function held(lock: string, options: { env?: NodeJS.ProcessEnv; timeout?: number } = {}): boolean {
  const tried = spawnSync('perl', ['-MFcntl=:flock', '-e', 'open(my $f, "<", $ARGV[0]) or exit($!{ENOENT} ? 0 : 3); exit(flock($f, LOCK_EX | LOCK_NB) ? 0 : 1)', lock], { ...options, encoding: 'utf8' })
  if (tried.status === 0) return false
  if (tried.status === 1) return true
  throw new Error(`the lock ${lock} cannot be tried: ${tried.error ?? tried.stderr}`)
}

/** A lock held by this run until `release`. */
export interface Hold {
  release(): Promise<void>
}

/**
 * Takes `lock` (an exclusive flock, as a host takes its own, made if missing and never
 * truncated) without waiting, and holds it in a short perl until `release` closes its input,
 * or this process ends. Held by another, it throws.
 */
export async function hold(lock: string): Promise<Hold> {
  const p = spawn('perl', ['-MFcntl=:flock', '-e', 'open(my $f, ">>", $ARGV[0]) or exit 3; flock($f, LOCK_EX | LOCK_NB) or exit 1; $| = 1; print "held\\n"; 1 while <STDIN>', lock], { stdio: ['pipe', 'pipe', 'pipe'] })
  const exited = new Promise<number | null>(ok => p.once('exit', code => ok(code)))
  const taken = await new Promise<boolean>((ok, fail) => {
    p.once('error', fail)
    p.stdout.once('data', () => ok(true))
    void exited.then(() => ok(false))
  })
  if (!taken) {
    const code = await exited
    throw new Error(code === 1 ? `${lock} is held by another run` : `${lock} cannot be taken (perl exited ${code})`)
  }
  return {
    release: async () => {
      p.stdin.end()
      await exited
    },
  }
}

/**
 * Ends the hosts of `data`'s agents after their daemon stopped (they outlive it by design),
 * only for a daemon this run started and saw serve: with no signal, by the development build's
 * end file (`<data>/end`, which every host it started watches and ends at, its harness with
 * it), then every agent's lock tried until all are free, up to 15 s. The end file is the
 * stop's own: removed once every lock was taken and let go, so that the next daemon's hosts on
 * `data` live. A lock still held then throws, naming it, and nothing of `data` is removed.
 */
export async function endAgents(data: string) {
  const all = locks(data)
  if (all.length === 0) return
  const file = join(data, 'end')
  writeFileSync(file, '')
  const left = () => all.filter(l => held(l))
  const end = Date.now() + 15_000
  while (left().length > 0 && Date.now() < end) await new Promise(r => setTimeout(r, 100))
  const still = left()
  if (still.length > 0) throw new Error(`instance locks still held after the stop; ${data} is kept:\n${still.join('\n')}`)
  rmSync(file)
}

/** Ends `child` (SIGTERM, then SIGKILL after 10 s) and waits for its exit. */
export async function endChild(child: ChildProcess | null) {
  if (!child || !child.pid || child.exitCode !== null || child.signalCode !== null) return
  await new Promise<void>(ok => {
    const hard = setTimeout(() => child.kill('SIGKILL'), 10_000)
    child.once('exit', () => {
      clearTimeout(hard)
      ok()
    })
    child.kill('SIGTERM')
  })
}

function env(home: string): NodeJS.ProcessEnv {
  const e: NodeJS.ProcessEnv = { ...process.env, HOME: home }
  delete e.WORKRIVER_TOKEN
  return e
}

/** A daemon a run started and owns. */
export interface Served {
  child: ChildProcess
  machine: ChildProcess
  exited: Promise<never>
  bounce(meanwhile?: () => void | Promise<void>): Promise<void>
  /** Ends it once: a second call waits for the first and does nothing more. */
  stop(): Promise<void>
}

/**
 * Serves `data` with `binary` on `port` as a run that owns it. The tests' lock on the directory
 * (`<data>.lock`, `hold`) is taken before the daemon starts: held by another run, this throws
 * and starts nothing. The daemon serves when it says so itself, by the line it prints once its
 * port is bound and it can be signed into (`serving <data> on 127.0.0.1:<port>`), never because
 * something answers on the port. Only then is the machine started. The data service names it
 * once its opening is accepted and bound. A start that fails (the daemon exits first, or says nothing
 * within `ms`) ends its own process, lets the lock go and throws: nothing else of `data` is
 * touched. Its output goes to `log`, line by line, as long as it runs. `stop` ends both services,
 * then the hosts it started (`endAgents`), then lets the lock go. `machineAt`: the machine
 * service's own directory, when it is not the data service's.
 */
export async function served(binary: string, data: string, port: number, env: NodeJS.ProcessEnv, log: number, ms: number, older?: string, onStop?: (failed: boolean) => Promise<void>, machineAt = data): Promise<Served> {
  const lock = await hold(`${data}.lock`)
  const args = ['serve', '--data', data, '--port', String(port)]
  if (older !== undefined) args.push('--seed-older', older)
  let child: ChildProcess | null = null
  let machine: ChildProcess | null = null
  let died!: (error: Error) => void
  const exited = new Promise<never>((_, reject) => { died = reject })
  // Ordinary page tests do not subscribe. Measurements can still race the original promise.
  void exited.catch(() => {})
  let bound = false
  let lost = false
  let drained: Promise<void> | undefined
  let stopping: Promise<void> | undefined
  const stop = () =>
    (stopping ??= (async () => {
      try {
        await Promise.all([endChild(child), endChild(machine)])
        if (bound) for (const dir of new Set([data, machineAt])) await endAgents(dir)
      } finally {
        await lock.release()
        // The page's stdout is piped. Its last line may arrive after exit.
        await drained
        await onStop?.(!bound || lost)
      }
    })())
  try {
    const word = `serving ${data} on 127.0.0.1:${port}`
    const binding = 'bound ' + JSON.parse(readFileSync(join(data, 'workriver.json'), 'utf8')).machine_id
    let bouncing = false
    const serve = () => {
      const page = spawn(binary, args, { env, stdio: ['ignore', 'pipe', log] })
      child = page
      drained = new Promise<void>(ok => page.once('close', () => ok()))
      return page
    }
    const page = serve()
    await new Promise<void>((ok, fail) => {
      const until = setTimeout(() => fail(new Error(`services did not start within ${ms / 1000} s`)), ms).unref()
      function watch(role: string, p: ChildProcess) {
        p.once('error', fail)
        p.once('exit', (code, signal) => {
          if (!bound) fail(new Error(`${role} exited before binding (${code ?? signal})`))
          else if (!stopping && !bouncing) {
            lost = true
            died(new Error(`${role} exited (${code ?? signal})`))
          }
        })
      }
      watch('serve', page)
      createInterface({ input: page.stdout! }).on('line', line => {
        writeSync(log, `${line}\n`)
        if (stopping) return
        if (line === word) {
          machine = spawn(binary, ['machine', '--data', machineAt, '--port', '0'], { env, stdio: ['ignore', log, log] })
          watch('machine', machine)
        } else if (line.startsWith('refused ')) {
          clearTimeout(until)
          fail(new Error(line))
        } else if (machine && line === binding) {
          clearTimeout(until)
          bound = true
          ok()
        }
      })
    })
    const bounce = async (meanwhile?: () => void | Promise<void>) => {
      bouncing = true
      await endChild(child)
      await drained
      await meanwhile?.()
      const again = serve()
      await new Promise<void>((ok, fail) => {
        again.once('error', fail).once('exit', (code, signal) => {
          if (bouncing) fail(new Error(`serve exited before serving again (${code ?? signal})`))
          else if (!stopping) {
            lost = true
            died(new Error(`serve exited (${code ?? signal})`))
          }
        })
        createInterface({ input: again.stdout! }).on('line', line => {
          writeSync(log, `${line}\n`)
          if (line === word) ok()
        })
      })
      bouncing = false
    }
    return { child: page, machine: machine!, exited, bounce, stop }
  } catch (e) {
    await stop()
    throw e
  }
}

export interface Api {
  get<T = any>(path: string): Promise<T>
  post<T = any>(path: string, body?: unknown): Promise<{ status: number; body: T }>
}

export interface Options {
  /** Cancels only the initial shell and account requests. */
  signal?: AbortSignal
  seed?: number
  /** SQL run on the seeded store before it is served: a state the seed has not (W13). */
  edit?: string
  /** Run on the data directory before it is served: files the seed has not. */
  before?: (data: string) => void
  /** Seed the two in-memory reports of machines.md 7.3 on the small profile's lost worker. */
  older?: boolean
  /** W33 searches only this run's private bin directory. */
  programs?: boolean
  /** The always-on machine's service in a directory of its own (`machineAt`), not the data service's. */
  apart?: boolean
  /** Both services mark what they commit and send, each in its own `measure/events` (dev/measure.rs). */
  marks?: boolean
}

/** One seeded directory per profile and seed, for this worker; each daemon serves a copy. */
const templates = new Map<string, string>()
process.on('exit', () => {
  for (const dir of templates.values()) rmSync(dir, { recursive: true, force: true })
})

function template(profile: Profile, seed: number): string {
  const key = `${profile}/${seed}`
  let dir = templates.get(key)
  if (!dir) {
    dir = temporary('template-')
    mkdirSync(join(dir, 'home'), { mode: 0o700 })
    execFileSync(BINARY, ['seed', '--data', join(dir, 'data'), '--profile', profile, '--seed', String(seed)], { env: env(join(dir, 'home')), stdio: 'ignore' })
    templates.set(key, dir)
  }
  return join(dir, 'data')
}

/** A copy of a seeded directory at `data`: the store names its own folders by their path. */
function copy(from: string, data: string) {
  execFileSync('cp', ['-Rp', from, data])
  const q = (s: string) => `'${s.replace(/'/g, "''")}'`
  execFileSync('sqlite3', [join(data, 'workriver.sqlite'), `update agent set dir = replace(dir, ${q(from)}, ${q(data)});`], { stdio: 'ignore' })
  for (const file of ['seeded', 'workriver.json']) {
    const path = join(data, file)
    writeFileSync(path, readFileSync(path, 'utf8').split(from).join(data))
  }
}

export function lostWorker(data: string): string {
  return execFileSync('sqlite3', [join(data, 'workriver.sqlite'), "SELECT agent.id FROM agent JOIN machine ON machine.id=agent.machine_id WHERE machine.name='lab-1' AND agent.role='worker' AND agent.state='lost'"], { encoding: 'utf8' }).trim()
}

/** Where the service of `data` marks its commits and sends, from its next start on. */
export function marked(data: string) {
  mkdirSync(join(data, 'measure'), { mode: 0o700 })
  writeFileSync(join(data, 'measure', 'events'), '')
}

/** Seeds `profile` (including the machine in 'empty') into a new directory and serves it. */
export async function daemon(profile: Profile = 'demo', o: Options = {}, onStop?: (dir: string, failed: boolean, password?: string) => Promise<void>): Promise<Daemon> {
  const seed = o.seed ?? 1
  const dir = temporary('d-')
  const home = join(dir, 'home')
  const data = join(dir, 'data')
  mkdirSync(home, { mode: 0o700 })
  copy(template(profile, seed), data)
  if (o.edit) execFileSync('sqlite3', [join(data, 'workriver.sqlite'), o.edit], { stdio: 'ignore' })
  o.before?.(data)
  const machineAt = o.apart ? join(dir, 'always-on') : data
  if (o.apart) {
    mkdirSync(machineAt, { mode: 0o700 })
    // The same machine and socket, both written whole in it.
    writeFileSync(join(machineAt, 'workriver.json'), readFileSync(join(data, 'workriver.json')), { mode: 0o600 })
  }
  if (o.marks) for (const at of new Set([data, machineAt])) marked(at)
  const port = await freePort()
  const origin = `http://127.0.0.1:${port}`
  let run: Served
  let start: () => Promise<Served>
  let startedAt: number
  let client: Awaited<ReturnType<typeof pageClient>> | undefined
  let log: number | undefined
  const remove = () => {
    if (log !== undefined) {
      closeSync(log)
      log = undefined
    }
    rmSync(dir, { recursive: true, force: true })
  }
  try {
    const older = o.older ? lostWorker(data) : undefined
    const service = env(home)
    // Request faults are warnings. Include the machine's startup count in the shared log.
    service.RUST_LOG = 'warn,workriver::agents::sidecars::processes=info,workriver::http::changes=info'
    if (o.programs) {
      const bin = join(home, 'bin')
      mkdirSync(bin, { mode: 0o700 })
      service.PATH = bin
      service.SHELL = join(home, 'login')
      writeFileSync(service.SHELL, '#!/bin/sh\nexec /bin/sh -c "$3"\n', { mode: 0o700 })
    }
    log = openSync(join(dir, 'serve.log'), 'a')
    start = () => {
      startedAt = Date.now()
      return served(BINARY, data, port, service, log!, 30_000, older,
        async failed => onStop?.(dir, failed || !client, client?.account.password), machineAt)
    }
    run = await start()
  } catch (e) {
    remove()
    throw e
  }
  // Everything this daemon started ends, each waited for (`served`). Its directory goes only
  // once every lock is free; else the run fails, and the directory stays to be looked at.
  const end = async () => {
    await run.stop()
    remove()
  }
  try {
    // The page it serves is the build: else the daemon was built before `pnpm build`.
    const shell = await (await fetch(`${origin}/`, { signal: o.signal })).text()
    const built = readdirSync(resolve(import.meta.dirname, '../dist/assets')).find(f => /^next-.*\.js$/.test(f))
    if (!built || !shell.includes(built)) throw new Error(`the daemon serves another build than dist/ (${built}): build it again after pnpm build`)
    client = await pageClient(data, origin, o.signal)
  } catch (e) {
    await end()
    throw e
  }
  const restart = async () => {
    await run.stop()
    run = await start()
  }
  const stop = () => {
    live.delete(d)
    return end()
  }
  const d: Daemon = { dir, data, machineAt, port, ...client, restart, bounce: m => run.bounce(m), stop, get startedAt() { return startedAt }, get exited() { return run.exited } }
  live.add(d)
  return d
}

/** Browser entry and a separate API session for setup, shared by tests and measurements. */
export async function pageClient(data: string, origin: string, signal?: AbortSignal) {
  const account = { name: 'browser fixture', password: randomBytes(32).toString('hex') }
  const body = JSON.stringify(account)
  await new Promise<void>((ok, fail) => {
    request({
      signal,
      socketPath: join(data, 'api.sock'), method: 'POST', path: '/api/v1/account/password',
      headers: { 'content-type': 'application/json', 'content-length': Buffer.byteLength(body) },
    }, response => {
      response.resume()
      if (response.statusCode === 200) ok()
      else fail(new Error('account setup failed with ' + response.statusCode))
    }).on('error', fail).end(body)
  })
  const login = async () => {
    const r = await fetch(`${origin}/api/sign-in`, { method: 'POST', headers: { 'content-type': 'application/json' }, body })
    if (!r.ok) throw new Error(`the sign-in was answered ${r.status}`)
    return ((await r.json()) as { token: string }).token
  }
  let session: Promise<string> | undefined
  const auth = () => session ??= login()
  const api: Api = {
    get: async path => {
      const r = await fetch(`${origin}${path}`, { headers: { authorization: `Bearer ${await auth()}` } })
      if (!r.ok) throw new Error(`GET ${path}: ${r.status} ${await r.text()}`)
      return r.json()
    },
    post: async (path, body) => {
      const r = await fetch(`${origin}${path}`, {
        method: 'POST',
        headers: { authorization: `Bearer ${await auth()}`, 'content-type': 'application/json' },
        body: body === undefined ? undefined : JSON.stringify(body),
      })
      return { status: r.status, body: await r.json() }
    },
  }
  return { origin, account, api }
}

/** A TCP forward to the daemon on a port of its own: the network between page and daemon. */
export interface Forward {
  port: number
  origin: string
  /** Every connection through it ends, and new ones are refused, until `restore`. */
  cut(): void
  restore(): void
  /**
   * What the daemon sends is lost from now on, and neither end is told: on the connections there
   * are, how many it answers, and on each made until `restore` (WebKit on Linux makes a new one
   * for every POST, whatever stands idle). Those stay so for good; the ones made after work.
   */
  silence(): number
  close(): Promise<void>
}

export async function forward(d: Daemon): Promise<Forward> {
  const port = await freePort()
  const open = new Set<Socket>()
  /** Of each connection not silent yet, what makes it so. */
  const hush = new Map<Socket, () => void>()
  let down = false
  let silent = false
  const server = createServer(client => {
    if (down) return client.destroy()
    const up = connect(d.port, '127.0.0.1')
    open.add(client).add(up)
    const end = () => {
      client.destroy()
      up.destroy()
      open.delete(client)
      open.delete(up)
      hush.delete(client)
    }
    client.on('error', end).on('close', end)
    up.on('error', end).on('close', end)
    client.pipe(up)
    up.pipe(client)
    const quiet = () => {
      up.unpipe(client)
      up.off('close', end).resume()
    }
    if (silent) quiet()
    else hush.set(client, quiet)
  })
  try {
    await once(server.listen(port, '127.0.0.1'), 'listening')
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code !== 'EADDRINUSE') throw error
    throw Object.assign(new Error(`forwarder port ${port} is already in use`, { cause: error }), { code: 'EADDRINUSE' })
  }
  return {
    port,
    origin: `http://127.0.0.1:${port}`,
    cut: () => {
      down = true
      for (const s of open) s.destroy()
      open.clear()
    },
    restore: () => {
      down = silent = false
    },
    silence: () => {
      silent = true
      const { size } = hush
      for (const quiet of hush.values()) quiet()
      hush.clear()
      return size
    },
    close: () => {
      for (const s of open) s.destroy()
      return new Promise(ok => server.close(() => ok()))
    },
  }
}

/** The project of `title`, and its intents under way by number. */
export async function project(d: Daemon, title: string) {
  const ps = await d.api.get<{ items: { id: string; title: string }[] }>('/api/projects')
  const p = ps.items.find(x => x.title === title)!
  const side = await d.api.get<{ items: { id: string; no: number; state: string; machine: string | null }[] }>(`/api/projects/${p.id}/sidebar`)
  return { id: p.id, intents: side.items, intent: (no: number) => side.items.find(i => i.no === no)! }
}

/** Use the form, then wait for the page to keep the session before navigating. */
export async function signIn(page: Page, d: Pick<Daemon, 'origin' | 'account'>, { port, path = '/' }: { port?: number; path?: string } = {}) {
  const origin = port ? 'http://127.0.0.1:' + port : d.origin
  await page.goto(origin + '/sign-in')
  // A second visit in the same browser already went home with its session.
  const signedIn = await page.evaluate(() => !!localStorage.getItem('workriver.session'))
  if (!signedIn) {
    await page.locator('input[autocomplete=username]').fill(d.account.name)
    const password = page.locator('input[autocomplete=current-password]')
    const answered = page.waitForResponse(r => new URL(r.url()).pathname === '/api/sign-in')
    // Even on failure, the runner's diagnostic snapshot must never see a filled password.
    await password.evaluate((el: HTMLInputElement, value) => {
      try {
        el.value = value
        el.form!.requestSubmit()
      } finally {
        el.value = ''
      }
    }, d.account.password)
    const r = await answered
    if (!r.ok()) throw new Error(`the sign-in was answered ${r.status()}`)
    const { token } = (await r.json()) as { token: string }
    // The token is compared in the page, never printed.
    await page.waitForFunction(t => localStorage.getItem('workriver.session') === t, token)
  }
  if (path !== '/') await page.goto(origin + path)
}
