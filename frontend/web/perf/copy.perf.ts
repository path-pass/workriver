// Real commits and the first frame showing the corresponding row, on one clock.
import { expect, test, type Page } from '@playwright/test'
import { execFileSync, spawnSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { writeFile } from 'node:fs/promises'
import { setTimeout as delay } from "node:timers/promises"
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { BINARY, freePort } from '../e2e/daemon'
import { target, report } from './measure'

let t: Awaited<ReturnType<typeof target>>
let data: string
type Lead = { id: string; project: string; intent: string; role: string; situation: { row: string }; waits: { held: unknown; waiting: number }; unusable_reason: string | null }
let a: Lead
const trace = (...parts: string[]) => join(data, 'measure', ...parts)
const events = () => readFileSync(trace('events'), 'utf8').trim().split('\n').map(s => s.split(' '))
const post = (text: string, to: string | null = null) => t.d.api.post('/api/chat/post', { place: 'intent:' + a.intent, text, to, draft: crypto.randomUUID() })
function one(path: string, sql: string, ...args: string[]) {
  const db = new DatabaseSync(path, { readOnly: true })
  try { return db.prepare(sql).get(...args)! } finally { db.close() }
}

test.beforeAll(async () => {
  const dir = mkdtempSync(join(tmpdir(), 'cp-'))
  data = join(dir, 'data')
  mkdirSync(join(dir, 'home'))
  execFileSync(BINARY, ['seed', '--data', data, '--profile', 'small', '--seed', '1'])
  mkdirSync(trace())
  writeFileSync(trace('events'), '')
  const port = await freePort()
  expect(port).not.toBe(47820)
  if (process.platform === 'darwin') expect(spawnSync('lsof', ['-nP', '-iTCP:' + port]).status).toBe(1)
  t = await target(data, port)
  await expect.poll(async () => {
    for (const p of (await t.d.api.get('/api/projects')).items) {
      const agents: Lead[] = (await t.d.api.get('/api/agents?project=' + p.id + '&state=live')).items
      const lead = agents.find(x => x.role === 'teamlead' && x.intent && x.situation.row === 'idle' && x.unusable_reason === null && x.waits.held === null && !x.waits.waiting)
      if (lead) { a = lead; return true }
    }
    return false
  }, { timeout: 60_000 }).toBe(true)
})
test.afterAll(async () => {
  if (t) {
    await t.stop()
    rmSync(join(data, '..'), { recursive: true })
  }
})

async function open(page: Page, output: boolean) {
  const u = new URL(t.d.code())
  await page.goto(u.origin + '/p/' + a.project + '/i/' + a.intent + '?perf=1' + (output ? '&view=agents&agent=' + a.id : '') + u.hash)
  await expect(page.locator(output ? "[data-output-list]" : "[data-conversation-list] [data-message]").last()).toBeVisible()
}

function drawn(page: Page, text: string, output: boolean) {
  return page.evaluate(({ text, output }) => new Promise<{ at: number; id: string }>((ok, fail) => {
    const start = Date.now()
    const look = () => {
      if (document.querySelector('[data-output-stopped]')) return fail(Error('output stopped'))
      const nodes = document.querySelectorAll<HTMLElement>(output ? '[data-output-list] [data-block="text"]' : '[data-conversation-list] [data-message]')
      if (Date.now() - start > 60_000) return fail(Error(JSON.stringify([...nodes].slice(-3).map(e=>[e.textContent?.slice(0,80),e.getBoundingClientRect().toJSON()]))))
      for (const e of nodes) {
        if (!e.textContent?.includes(text)) continue
        const r = e.getBoundingClientRect()
        if (e.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2))) {
          return ok({ at: Date.now(), id: (output ? e.dataset.seq : e.dataset.message)! })
        }
      }
      requestAnimationFrame(look)
    }
    requestAnimationFrame(look)
  }), { text, output })
}

function match(id: string, seen: string) {
  if (id !== seen) throw Error('wrong row ' + seen + ', expected ' + id)
}
async function other(page: Page) {
  const text = "other" + crypto.randomUUID().replaceAll("-", "") + " reply"
  const frame = drawn(page, text, false)
  const r = await post(text)
  expect(r.status).toBe(200)
  const seen = await frame
  match(r.body.message.id, seen.id)
  const marks = events().filter(([, k, id]) => k === 'message' && id === seen.id)
  expect(marks, 'one successful main commit for the drawn message').toHaveLength(1)
  return { id: seen.id, ms: seen.at - Number(marks[0][0]) }
}

async function reply(page: Page, hold = false) {
  const text = 'trace' + crypto.randomUUID().replaceAll('-', '')
  const frame = drawn(page, text, true)
  const fifo = trace(a.id)
  if (hold) execFileSync('mkfifo', [fifo])
  const r = await post(text, 'agent:' + a.id)
  expect(r.status).toBe(200)
  const mark = () => events().find(([, k, id, , word]) => k === 'source' && id === a.id && word === text)
  if (hold) {
    await expect.poll(() => existsSync(trace('held')) && !!mark()).toBe(true)
    // A known injected cost, only for calibration. Measure the actual interval.
    await delay(1000)
    await writeFile(fifo, 'go')
  }
  const seen = await frame
  const [commit, , , seq] = mark()!
  match(seq, seen.id)
  expect(() => match(seq, String(Number(seen.id) + 1))).toThrow('wrong row')
  const source = one(join(data, 'agents', a.id, 'output.sqlite'), "SELECT value AS file,body FROM meta,event WHERE key='file' AND seq=?", seq)
  expect(JSON.parse(String(source.body)).text).toBe(text)
  const copied = one(join(data, 'output.sqlite'), 'SELECT file,body FROM output WHERE agent_id=? AND seq=?', a.id, seq)
  expect(copied).toEqual(source)
  const copy = events().find(([, k, id, n]) => k === 'copy' && id === a.id && Number(n) >= Number(seq))!
  const held = hold ? Number(events().find(([, k]) => k === 'released')![0]) - Math.max(Number(commit), Number(readFileSync(trace('held')))) : 0
  return { seq, ms: seen.at - Number(commit), copy: Number(copy[0]) - Number(commit), draw: seen.at - Number(copy[0]), held }
}

test('calibrate commits and reject a wrong row', async ({ page, browserName }) => {
  await open(page, false)
  const message = await other(page)
  await open(page, true)
  const normal = await reply(page)
  const blocked = await reply(page, true)
  report({ item: 'calibration', browserName, message, normal, blocked, extra: blocked.ms - normal.ms, mismatch: 'rejected' })
  expect(blocked.held).toBeGreaterThan(0)
  expect(blocked.copy).toBeGreaterThanOrEqual(blocked.held)
})
