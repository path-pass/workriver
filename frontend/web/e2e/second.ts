// A second machine service on this computer, and the data service's clock held by a test.
import { spawn, type ChildProcess } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { connect, createServer, type Server, type Socket } from 'node:net'
import { expect, type Page } from '@playwright/test'
import type { Machines } from '../src/next/api/wire'
import { BINARY, endAgents, endChild, type Daemon } from './daemon'

/** The second machine: its own directory and home, the first one's harnesses. */
export class Second {
  child: ChildProcess | null = null
  readonly data: string
  readonly d: Daemon
  readonly id: string
  constructor(d: Daemon, id: string, name = 'mini') {
    this.d = d
    this.id = id
    this.data = join(d.dir, name)
    for (const dir of [this.data, `${this.data}-home`]) mkdirSync(dir, { mode: 0o700 })
    writeFileSync(join(this.data, 'workriver.json'), JSON.stringify({ machine_id: this.id, machine_name: name, socket: join(d.data, 'api.sock'), page_port: 0 }), { mode: 0o600 })
  }
  start() {
    this.child = spawn(BINARY, ['machine', '--data', this.data, '--port', '0'], {
      env: { HOME: `${this.data}-home`, PATH: process.env.PATH, TMPDIR: process.env.TMPDIR, SHELL: '/bin/sh' },
      stdio: 'ignore',
    })
  }
  async connect() {
    this.start()
    await this.is(true)
  }
  /** Ended as its user ends it. */
  async leave() {
    await endChild(this.child)
    await this.is(false)
  }
  /** Killed, as when its power goes: also while it is held still. */
  async cut() {
    const gone = new Promise(ok => this.child!.once('exit', ok))
    this.child!.kill('SIGKILL')
    await gone
    // On record, not only unbound: the link is gone a moment before the time is written.
    await expect.poll(async () => { const m = await this.row(); return !m.connected && m.heard_at_ms !== null && m.heard_at_ms !== undefined }).toBe(true)
  }
  is = (connected: boolean) => expect.poll(async () => (await this.row()).connected).toBe(connected)
  row = async () => (await this.d.api.get<Machines>('/api/machines')).items.find(m => m.id === this.id)!
  async end() {
    await endChild(this.child)
    await endAgents(this.data)
  }
}

/** The one way from a second machine to the data service: cut, both services run on. */
export class Link {
  private readonly open = new Set<Socket>()
  private readonly server: Server
  private down = false
  constructor(m: { data: string; d: { data: string } }) {
    const at = join(m.data, 'link.sock')
    const file = join(m.data, 'workriver.json')
    writeFileSync(file, JSON.stringify({ ...JSON.parse(readFileSync(file, 'utf8')), socket: at }), { mode: 0o600 })
    this.server = createServer(near => {
      if (this.down) return near.destroy()
      const far = connect(join(m.d.data, 'api.sock'))
      for (const [a, b] of [[near, far], [far, near]] as const) {
        this.open.add(a)
        a.on('error', () => {}).on('close', () => { this.open.delete(a); b.destroy() })
        a.pipe(b)
      }
    }).listen(at)
  }
  cut() {
    this.down = true
    for (const s of this.open) s.destroy()
  }
  restore() { this.down = false }
  end() {
    this.cut()
    return new Promise<void>(ok => this.server.close(() => ok()))
  }
}

/** The data service's clock, held; the pages' own goes with it. */
export class Clock {
  private readonly from = Date.now()
  at = this.from
  readonly d: Daemon
  readonly pages: Page[]
  constructor(d: Daemon, pages: Page[]) {
    this.d = d
    this.pages = pages
  }
  /** Returns once the service has taken it. */
  async pass(ms: number) {
    this.at += ms
    const file = join(this.d.data, 'clock')
    writeFileSync(`${file}.new`, String(this.at))
    renameSync(`${file}.new`, file)
    await expect.poll(() => existsSync(file)).toBe(false)
  }
  /** The pages' minute comes, at the service's time. */
  async minute() {
    for (const p of this.pages) await p.evaluate(ms => (window as unknown as { minute(ms: number): void }).minute(ms), this.at - this.from)
  }
}
