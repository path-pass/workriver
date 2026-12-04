// A daemon of made-up data for the page's tests: the development binary `workriver-next`
// (built with `cargo build -p workriver --features dev --bin workriver-next`, after
// `pnpm build`, since it serves the build it embeds), seeded into a new temporary directory,
// with a temporary HOME, on a port the system gives. Never the user's own data or service.
//
// Every temporary directory is under one parent in the repository's target/ (TEMP, or
// WORKRIVER_E2E_TMP). Whatever a daemon started (the daemon, its agents' hosts, which end
// their harnesses) ends with `stop`, which waits for each to exit before its directory is
// removed, and with a start that throws, before the throw.
import { execFileSync, spawn, type ChildProcess } from 'node:child_process'
import { chmodSync, mkdirSync, mkdtempSync, openSync, readdirSync, readFileSync, readlinkSync, rmSync, writeFileSync } from 'node:fs'
import { connect, createServer, type Socket } from 'node:net'
import { join, resolve } from 'node:path'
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
  port: number
  origin: string
  /** A fresh sign-in address: the origin (or a forward's port) with a one-time code in its fragment. */
  code(port?: number): string
  stop(): Promise<void>
  /** The API as the user, with a session of its own (for what the test sets up or checks). */
  api: Api
  /** Ends the host of one agent, the process its lock names (it dies: the agent is stopped). */
  kill(agent: string): void
}

/**
 * An agent's host as its instance lock names it (`<data>/agents/<id>/lock`: the pid and the
 * start of the process that holds it). Hosts outlive their daemon by design; they are found
 * and ended by this alone, never by a name or a pattern.
 */
interface Holder {
  lock: string
  pid: number
  start: number
}

/** The holders the locks of `data`'s agents name (one agent's, given `agent`). */
function holders(data: string, agent?: string): Holder[] {
  const dir = join(data, 'agents')
  let ids: string[]
  try {
    ids = agent === undefined ? readdirSync(dir) : [agent]
  } catch {
    return [] // no agent ever started
  }
  return ids.flatMap(id => {
    const lock = join(dir, id, 'lock')
    try {
      const h = JSON.parse(readFileSync(lock, 'utf8')) as { pid: number; start: number }
      return Number.isInteger(h.pid) && h.pid > 0 ? [{ lock, pid: h.pid, start: h.start }] : []
    } catch {
      return [] // no lock, or none written into it yet: nobody named
    }
  })
}

/** Whether process `pid` started when the lock says (`start`, µs: since the epoch on macOS, since boot on Linux). */
function startedAt(pid: number, start: number): boolean {
  try {
    if (process.platform === 'linux') {
      const stat = readFileSync(`/proc/${pid}/stat`, 'utf8')
      const ticks = Number(stat.slice(stat.lastIndexOf(')') + 2).split(' ')[19])
      const hz = Number(execFileSync('getconf', ['CLK_TCK'], { encoding: 'utf8' }))
      return Math.floor((ticks * 1_000_000) / hz) === start
    }
    // `ps` gives the start to the second, in local time.
    const lstart = execFileSync('ps', ['-o', 'lstart=', '-p', String(pid)], { encoding: 'utf8', env: { ...process.env, LC_ALL: 'C' } }).trim()
    return Math.floor(Date.parse(lstart) / 1000) === Math.floor(start / 1_000_000)
  } catch {
    return false // not there
  }
}

/** Whether process `pid` has the file `path` open. */
function opened(pid: number, path: string): boolean {
  try {
    if (process.platform === 'linux') return readdirSync(`/proc/${pid}/fd`).some(fd => readlinkSync(`/proc/${pid}/fd/${fd}`) === path)
    execFileSync('lsof', ['-a', '-p', String(pid), '--', path], { stdio: 'ignore' })
    return true
  } catch {
    return false
  }
}

/** Whether the process the lock names is there, is that process, and holds the lock open. */
function holds(h: Holder): boolean {
  return startedAt(h.pid, h.start) && opened(h.pid, h.lock)
}

/** Signals the process `h` names, only while it is the one that holds its lock. */
function signal(h: Holder, sig: NodeJS.Signals) {
  if (!holds(h)) return
  try {
    process.kill(h.pid, sig)
  } catch {
    /* gone meanwhile */
  }
}

/**
 * Ends the hosts still holding the locks of `data`'s agents (after their daemon stopped): each
 * by the identity its lock names, SIGTERM, up to 10 s, then SIGKILL, up to 5 s. Then every lock
 * is free, or this throws, before anything of `data` is removed.
 */
export async function endAgents(data: string) {
  const left = () => holders(data).filter(holds)
  const wait = async (ms: number) => {
    const end = Date.now() + ms
    while (left().length > 0 && Date.now() < end) await new Promise(r => setTimeout(r, 100))
  }
  for (const h of left()) signal(h, 'SIGTERM')
  await wait(10_000)
  for (const h of left()) signal(h, 'SIGKILL')
  await wait(5_000)
  const held = left()
  if (held.length > 0) throw new Error(`instance locks of ${data} still held: ${held.map(h => `${h.lock} by ${h.pid}`).join(', ')}`)
}

/** Ends `child` (SIGTERM, then SIGKILL after 10 s) and waits for its exit. */
export async function endChild(child: ChildProcess | null) {
  if (!child || child.exitCode !== null || child.signalCode !== null) return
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
  const e: NodeJS.ProcessEnv = { ...process.env, HOME: home, WORKRIVER_USER: '1' }
  delete e.WORKRIVER_TOKEN
  return e
}

async function until(f: () => Promise<boolean>, ms: number, what: string) {
  const end = Date.now() + ms
  while (Date.now() < end) {
    if (await f().catch(() => false)) return
    await new Promise(r => setTimeout(r, 100))
  }
  throw new Error(`timed out: ${what}`)
}

export interface Api {
  get<T = any>(path: string): Promise<T>
  post<T = any>(path: string, body?: unknown): Promise<{ status: number; body: T }>
}

export interface Options {
  seed?: number
  /** SQL run on the seeded store before it is served: a state the seed has not (W13). */
  edit?: string
}

/** One seeded directory per profile and seed, for this worker; each daemon serves a copy. */
const templates = new Map<string, string>()
process.on('exit', () => {
  for (const dir of templates.values()) rmSync(dir, { recursive: true, force: true })
})

function template(profile: Exclude<Profile, 'empty'>, seed: number): string {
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
  const seeded = join(data, 'seeded')
  writeFileSync(seeded, readFileSync(seeded, 'utf8').split(from).join(data))
}

/** Seeds `profile` (none for 'empty') into a new directory and serves it. */
export async function daemon(profile: Profile = 'demo', o: Options = {}): Promise<Daemon> {
  const seed = o.seed ?? 1
  const dir = temporary('d-')
  const home = join(dir, 'home')
  const data = join(dir, 'data')
  mkdirSync(home, { mode: 0o700 })
  if (profile !== 'empty') copy(template(profile, seed), data)
  else mkdirSync(data, { mode: 0o700 })
  if (o.edit) execFileSync('sqlite3', [join(data, 'workriver.sqlite'), o.edit], { stdio: 'ignore' })
  const port = await freePort()
  const origin = `http://127.0.0.1:${port}`
  let child: ChildProcess | null = null
  const start = async () => {
    const log = openSync(join(dir, 'serve.log'), 'a')
    child = spawn(BINARY, ['serve', '--data', data, '--port', String(port)], { env: env(home), stdio: ['ignore', log, log] })
    await until(async () => (await fetch(`${origin}/api/session`)).status === 401, 30_000, `${origin} to serve`)
    // The page it serves is the build: else the daemon was built before `pnpm build`.
    const shell = await (await fetch(`${origin}/`)).text()
    const built = readdirSync(resolve(import.meta.dirname, '../dist/assets')).find(f => /^next-.*\.js$/.test(f))
    if (!built || !shell.includes(built)) throw new Error(`the daemon serves another build than dist/ (${built}): build it again after pnpm build`)
  }
  // Everything this daemon started ends, each waited for: the daemon, then the hosts it
  // started (the daemon cannot close an agent yet: W29 is not built), each by the identity its
  // lock names. Its directory goes only once every lock is free; else the run fails, and the
  // directory stays to be looked at.
  const end = async () => {
    await endChild(child)
    child = null
    await endAgents(data)
    rmSync(dir, { recursive: true, force: true })
  }
  try {
    await start()
  } catch (e) {
    await end()
    throw e
  }
  const code = (forward?: number) =>
    execFileSync(BINARY, ['open', '--data', data, '--print', ...(forward ? ['--port', String(forward)] : [])], { env: env(home), encoding: 'utf8' }).trim()
  let token: string | null = null
  const auth = async () => {
    if (token) return token
    const c = /#code=([0-9a-f]{64})$/.exec(code())![1]
    const r = await fetch(`${origin}/api/sign-in`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ code: c }) })
    token = ((await r.json()) as { token: string }).token
    return token
  }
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
  return {
    dir,
    data,
    port,
    origin,
    code,
    api,
    stop: end,
    kill: agent => holders(data, agent).forEach(h => signal(h, 'SIGKILL')),
  }
}

/** A TCP forward to the daemon on a port of its own: the network between page and daemon. */
export interface Forward {
  port: number
  origin: string
  /** Every connection through it ends, and new ones are refused, until `restore`. */
  cut(): void
  restore(): void
  close(): Promise<void>
}

export async function forward(d: Daemon): Promise<Forward> {
  const port = await freePort()
  const open = new Set<Socket>()
  let down = false
  const server = createServer(client => {
    if (down) return client.destroy()
    const up = connect(d.port, '127.0.0.1')
    open.add(client).add(up)
    const end = () => {
      client.destroy()
      up.destroy()
      open.delete(client)
      open.delete(up)
    }
    client.on('error', end).on('close', end)
    up.on('error', end).on('close', end)
    client.pipe(up)
    up.pipe(client)
  })
  await new Promise<void>(ok => server.listen(port, '127.0.0.1', ok))
  return {
    port,
    origin: `http://127.0.0.1:${port}`,
    cut: () => {
      down = true
      for (const s of open) s.destroy()
      open.clear()
    },
    restore: () => {
      down = false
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

/** Signs the page in: opens the address `open` prints, as the user does. */
export async function signIn(page: Page, d: Daemon, through?: Forward) {
  await page.goto(d.code(through?.port))
  await page.waitForURL(u => !u.hash.startsWith('#code='))
}
