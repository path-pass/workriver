// What the measurements share: the daemon, the statistics of perf.md 5, the report.
import { execFileSync, spawnSync } from 'node:child_process'
import { appendFileSync, mkdirSync, openSync } from 'node:fs'
import { DatabaseSync } from 'node:sqlite'
import { join, resolve } from 'node:path'
import { BINARY, daemon, freePort, served, type Daemon } from '../e2e/daemon'

export const OUT = resolve(import.meta.dirname, '../../../.local/perf')

/** The daemon to measure: `data` (PERF_DATA) served as it is, or a copy of `small`; `stop` ends all it started. */
export async function target(data = process.env.PERF_DATA, port?: number): Promise<{ d: Pick<Daemon, 'origin' | 'code' | 'api'>; stop: () => Promise<void>; data: string; dir: string; pids?: number[]; exited?: Promise<never> }> {
  if (!data) {
    const d = await daemon('small')
    return { d, stop: d.stop, data: 'small (seed 1)', dir: d.data }
  }
  const binary = process.env.PERF_BINARY ?? BINARY
  const home = join(resolve(data, '..'), 'home')
  const env: NodeJS.ProcessEnv = { ...process.env, HOME: home, WORKRIVER_USER: '1' }
  delete env.WORKRIVER_TOKEN
  if (port === undefined) {
    port = await freePort()
    if (port === 47820 || (process.platform === 'darwin' && spawnSync('lsof', ['-nP', '-iTCP:' + port]).status !== 1)) throw Error('port unavailable')
  }
  const origin = `http://127.0.0.1:${port}`
  mkdirSync(OUT, { recursive: true })
  // The run owns `data` from before its daemon starts until its stop has ended every host
  // there; a start that fails or is refused ends its own process alone (`served`).
  const run = await served(binary, data, port, env, openSync(join(OUT, 'serve.log'), 'a'), 120_000)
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
    dir: data,
    stop: run.stop, exited: run.exited, pids: [run.child.pid!, run.machine.pid!],
  }
}

/** The seeded marker records a directory, not a profile. Check the actual channel and graph workloads. */
export function yearData(data = process.env.PERF_DATA): boolean {
  if (!data) return false
  // The same view of the file as the one the measured target is chosen from (channel.perf.ts, flow.perf.ts).
  const db = new DatabaseSync(`file:${join(data, 'workriver.sqlite')}?immutable=1`, { readOnly: true })
  try {
    const row = db.prepare(`
      WITH channels AS (
        SELECT count(*) AS messages FROM message JOIN intent ON intent.id = message.intent_id
        WHERE thread_root IS NULL GROUP BY intent_id
      ), largest AS (
        SELECT intent_id, count(*) AS tasks FROM task JOIN intent ON intent.id = task.intent_id
        GROUP BY intent_id ORDER BY tasks DESC, intent_id LIMIT 1
      )
      SELECT (SELECT count(*) FROM task) >= 30000
        AND (SELECT count(*) FROM message) >= 500000
        AND (SELECT max(messages) FROM channels) >= 60000
        AND (SELECT count(*) FROM channels WHERE messages > 10000) >= 6
        AND EXISTS (
          SELECT 1 FROM largest WHERE tasks >= 1500
            AND (SELECT count(*) FROM line WHERE intent_id = largest.intent_id) >= 120
            AND (SELECT count(*) FROM finding JOIN task ON task.id = finding.task_id
                 WHERE task.intent_id = largest.intent_id) >= 4000
        ) AS full
    `).get()
    return row?.full === 1
  } finally {
    db.close()
  }
}

export const yearRequired = 'Not measured: the blocking tier requires the full year data set'

/** The sample at quantile `q` (p95: the 48th of 50), as measured. */
function quantile(xs: number[], q: number) {
  const s = [...xs].sort((a, b) => a - b)
  return s[Math.min(s.length - 1, Math.ceil(q * s.length) - 1)]!
}

/** The p95 of samples as measured: a tier is judged on this, never on the rounded report. */
export function p95(xs: number[]) {
  if (xs.length < 50) throw new Error(`p95 requires 50 samples, got ${xs.length}`)
  return quantile(xs, 0.95)
}

/** Descriptive samples in ms. Report p95 only with at least 50 observations. */
export function stats(xs: number[]) {
  const r = (x: number) => Math.round(x * 10) / 10
  return { n: xs.length, p50: r(quantile(xs, 0.5)), ...(xs.length >= 50 ? { p95: r(p95(xs)) } : {}), max: r(Math.max(...xs)) }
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
function webkitCpu() {
  const out = execFileSync('ps', ['-Ao', 'pid=,time=,command='], { encoding: 'utf8' })
  return webkitCpuSeconds(out, process.env.PLAYWRIGHT_BROWSERS_PATH)
}

/**
 * The CPU seconds of each WebKit process of the browsers folder `root` (this run's): another
 * run's WebKit on the same machine, from another folder, is not counted. Runs that share one
 * folder share the count, so a measurement wants a folder of its own.
 */
export function webkitCpuSeconds(out: string, root?: string): Map<number, number> {
  const seconds = new Map<number, number>()
  const of = root === undefined ? 'pw-browsers/webkit' : `${root.replace(/\/+$/, '')}/webkit`
  for (const line of out.split('\n')) {
    if (!line.includes(of)) continue
    const m = /^\s*(\d+)\s+(?:(\d+)-)?(?:(\d+):)?(\d+):(\d+(?:\.\d+)?)\s/.exec(line)
    if (!m) throw new Error('Invalid WebKit CPU time in ps output')
    const [, pid, days, hours, mins, secs] = m
    seconds.set(Number(pid), Number(days ?? 0) * 86400 + Number(hours ?? 0) * 3600 + Number(mins) * 60 + Number(secs))
  }
  if (!seconds.size) throw new Error('No Playwright WebKit process in ps output')
  return seconds
}

/** Decision 148's measure: the page left as it is for 120 s, the WebKit processes' CPU over the last 10 s. */
export async function idleShare(page: Pick<import('@playwright/test').Page, 'waitForTimeout'>): Promise<{ share: number; cpu_s: number; wall_s: number }> {
  await page.waitForTimeout(IDLE_MS - WINDOW_MS)
  const c0 = webkitCpu()
  const t0 = Date.now()
  await page.waitForTimeout(WINDOW_MS)
  const c1 = webkitCpu()
  const wall = (Date.now() - t0) / 1000
  for (const pid of c0.keys()) {
    if (!c1.has(pid)) throw new Error(`WebKit process ${pid} disappeared during the CPU measurement`)
  }
  let used = 0
  for (const [pid, seconds] of c1) {
    const delta = seconds - (c0.get(pid) ?? 0)
    if (delta < 0) throw new Error(`WebKit CPU time decreased for process ${pid}`)
    used += delta
  }
  return { share: (used / wall) * 100, cpu_s: Math.round(used * 1000) / 1000, wall_s: wall }
}
