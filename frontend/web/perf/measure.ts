// What the measurements share: the daemon, the statistics of perf.md 5, the report.
import { execFileSync, spawn } from 'node:child_process'
import { appendFileSync, mkdirSync, openSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { BINARY, daemon, endAgents, endChild, freePort, type Daemon } from '../e2e/daemon'

export const OUT = resolve(import.meta.dirname, '../../../.local/perf')

/** The daemon to measure: `data` (PERF_DATA) served as it is, or a copy of `small`; `stop` ends all it started. */
export async function target(data = process.env.PERF_DATA): Promise<{ d: Pick<Daemon, 'origin' | 'code' | 'api'>; stop: () => Promise<void>; data: string }> {
  if (!data) {
    const d = await daemon('small')
    return { d, stop: d.stop, data: 'small (seed 1)' }
  }
  const binary = process.env.PERF_BINARY ?? BINARY
  const home = join(resolve(data, '..'), 'home')
  const env: NodeJS.ProcessEnv = { ...process.env, HOME: home, WORKRIVER_USER: '1' }
  delete env.WORKRIVER_TOKEN
  const port = await freePort()
  const origin = `http://127.0.0.1:${port}`
  mkdirSync(OUT, { recursive: true })
  const log = openSync(join(OUT, 'serve.log'), 'a')
  const child = spawn(binary, ['serve', '--data', data, '--port', String(port)], { env, stdio: ['ignore', log, log] })
  // A start that fails, or is refused (another daemon serves `data`), ends its own process
  // alone: the directory, and the agents there, are not this run's.
  try {
    const end = Date.now() + 120_000
    for (;;) {
      if ((await fetch(`${origin}/api/session`).then(r => r.status, () => 0)) === 401) break
      if (child.exitCode !== null || Date.now() > end) throw new Error('the daemon did not serve')
      await new Promise(r => setTimeout(r, 200))
    }
  } catch (e) {
    await endChild(child)
    throw e
  }
  // The daemon seen serving, and every host it started for the data's agents (they outlive
  // it by design), each waited for.
  const stop = async () => {
    await endChild(child)
    await endAgents(data)
  }
  const code = () => execFileSync(binary, ['open', '--data', data, '--print'], { env, encoding: 'utf8' }).trim()
  let token: string | null = null
  const auth = async () => {
    if (token) return token
    const c = /#code=([0-9a-f]{64})$/.exec(code())![1]
    const r = await fetch(`${origin}/api/sign-in`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ code: c }) })
    token = ((await r.json()) as { token: string }).token
    return token
  }
  const api: Daemon['api'] = {
    get: async path => (await fetch(`${origin}${path}`, { headers: { authorization: `Bearer ${await auth()}` } })).json(),
    post: async (path, body) => {
      const r = await fetch(`${origin}${path}`, { method: 'POST', headers: { authorization: `Bearer ${await auth()}`, 'content-type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) })
      return { status: r.status, body: await r.json() }
    },
  }
  return {
    d: { origin, code, api },
    data,
    stop,
  }
}

/** The sample at quantile `q` (p95: the 48th of 50), as measured. */
function quantile(xs: number[], q: number) {
  const s = [...xs].sort((a, b) => a - b)
  return s[Math.min(s.length - 1, Math.ceil(q * s.length) - 1)]!
}

/** The p95 of samples as measured: a tier is judged on this, never on the rounded report. */
export function p95(xs: number[]) {
  return quantile(xs, 0.95)
}

/** p50 and p95 (the 48th of 50) of samples, in ms, rounded for the report. */
export function stats(xs: number[]) {
  const r = (x: number) => Math.round(x * 10) / 10
  return { n: xs.length, p50: r(quantile(xs, 0.5)), p95: r(p95(xs)), max: r(Math.max(...xs)) }
}

/** Which tier a p95 as measured met (perf.md 2): the aim, only the blocking one, or none. */
export function met(p95: number, tiers: { aim: number; blocking: number }): 'aim' | 'blocking' | 'missed' {
  return p95 <= tiers.aim ? 'aim' : p95 <= tiers.blocking ? 'blocking' : 'missed'
}

/** One line of the report (JSON lines), with the browser and the data it ran on. */
export function report(entry: Record<string, unknown>) {
  mkdirSync(OUT, { recursive: true })
  appendFileSync(join(OUT, 'report.jsonl'), `${JSON.stringify({ at: new Date().toISOString(), ...entry })}\n`)
  console.log(JSON.stringify(entry))
}

/** perf.md 5: 3 warm-ups not counted, then 50 samples. */
export async function samples(n: number, one: (k: number) => Promise<number>): Promise<number[]> {
  const out: number[] = []
  for (let k = 0; k < 3 + n; k++) {
    const v = await one(k)
    if (k >= 3) out.push(v)
  }
  return out
}

/** Waits until the page has made no request for 3 s (the daemon's start settles). */
export async function settledPage(page: import('@playwright/test').Page) {
  let last = Date.now()
  const on = () => (last = Date.now())
  page.on('request', on)
  while (Date.now() - last < 3000) await new Promise(r => setTimeout(r, 250))
  page.off('request', on)
}

// Decision 148 (idle.perf.ts says how): the CPU time of Playwright's WebKit processes.
const IDLE_MS = 120_000
const WINDOW_MS = 10_000

/** CPU seconds used so far by every WebKit process of Playwright's. */
export function webkitCpu(): number {
  const out = execFileSync('ps', ['-Ao', 'time=,command='], { encoding: 'utf8' })
  let sum = 0
  for (const line of out.split('\n')) {
    if (!/pw-browsers\/webkit/.test(line)) continue
    const m = /^\s*(?:(\d+)-)?(?:(\d+):)?(\d+):(\d+(?:\.\d+)?)\s/.exec(line)
    if (!m) continue
    const [, days, hours, mins, secs] = m
    sum += Number(days ?? 0) * 86400 + Number(hours ?? 0) * 3600 + Number(mins) * 60 + Number(secs)
  }
  return sum
}

/** Decision 148's measure: the page left as it is for 120 s, the WebKit processes' CPU over the last 10 s. */
export async function idleShare(page: import('@playwright/test').Page): Promise<{ share: number; cpu_s: number; wall_s: number }> {
  await page.waitForTimeout(IDLE_MS - WINDOW_MS)
  const c0 = webkitCpu()
  const t0 = Date.now()
  await page.waitForTimeout(WINDOW_MS)
  const c1 = webkitCpu()
  const wall = (Date.now() - t0) / 1000
  return { share: Math.round(((c1 - c0) / wall) * 10000) / 100, cpu_s: Math.round((c1 - c0) * 1000) / 1000, wall_s: wall }
}
