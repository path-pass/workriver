// Run a fresh seed for each card. The browser and both services use the same epoch.
import { expect, test, type Page } from '@playwright/test'
import { execFileSync, spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { BINARY, freePort } from '../e2e/daemon'
import { target, OUT } from './measure'
import { card, untilEvent } from './copyTrace'
import { check } from './approvalCheck'
import { history } from './behind'

type Service = Awaited<ReturnType<typeof target>>
type Lead = { id: string; project: string; intent: string }

function one(path: string, sql: string, ...args: string[]) {
  const db = new DatabaseSync(path, { readOnly: true })
  try { return db.prepare(sql).get(...args)! } finally { db.close() }
}

async function start(data: string) {
  const port = await freePort()
  expect(port).not.toBe(47820)
  if (process.platform === 'darwin') expect(spawnSync('lsof', ['-nP', '-iTCP:' + port]).status).toBe(1)
  process.env.SAMPLE_PORT = String(port)
  return target(data)
}

async function leads(t: Service, ids: string[] = []) {
  const local = JSON.parse(readFileSync(join(t.dir, 'workriver.json'), 'utf8')).machine_id
  const found = new Map<string, Lead>()
  while (found.size < 2) {
    for (const p of (await t.d.api.get('/api/projects')).items) {
      const agents = (await t.d.api.get('/api/agents?project=' + p.id + '&state=live')).items
      for (const x of agents) {
        if (x.machine === local && (!ids.length || ids.includes(x.id)) && x.role === 'teamlead' && x.intent &&
          x.situation.row === 'idle' && x.unusable_reason === null && !x.waits.held && !x.waits.waiting) found.set(x.id, x)
      }
    }
  }
  return [...found.values()]
}

async function post(data: string, a: Lead) {
  const { secret } = one(join(data, 'workriver.sqlite'),
    "SELECT secret FROM token WHERE agent_id=? AND kind='agent' AND ended_at IS NULL", a.id)
  const r = await fetch('http://127.0.0.1:' + process.env.SAMPLE_PORT + '/api/chat/post', {
    method: 'POST', headers: { authorization: 'Bearer ' + secret, 'content-type': 'application/json' },
    body: JSON.stringify({ place: 'intent:' + a.intent, text: 'queued message', to: null }),
  })
  expect(r.status).toBe(200)
  expect(await r.json()).toEqual({ kept: 1 })
}

async function sample(page: Page, data: string, out: string) {
  const dir = join(data, 'measure')
  const log = join(dir, 'events')
  const main = join(data, 'workriver.sqlite')
  const until = (f: (e: string[]) => boolean) => untilEvent(log, f)
  const events = () => readFileSync(log, 'utf8').trim().split('\n').map(s => s.split(' '))
  const fifo = (name: string) => execFileSync('mkfifo', [join(dir, name)])
  mkdirSync(dir)
  writeFileSync(log, '')
  fifo('cut')
  const setup = await start(data)
  let a: Lead, writer: Lead
  try {
    expect(readFileSync(log, 'utf8')).toContain(' bound ')
    ;[a, writer] = await leads(setup)
    await until(([, k]) => k === 'walked')
    await writeFile(join(dir, 'cut'), 'go')
    await until(([, k]) => k === 'left')
    await post(data, writer)
  } finally {
    await setup.stop()
  }
  rmSync(join(dir, 'cut'))
  writeFileSync(join(out, 'setup'), readFileSync(log))
  const heads = history(data, a.id, 1, 6000)
  writeFileSync(log, '')
  fifo('resume')
  const t = await start(data)
  try {
    await until(([, k]) => k === 'walked')
    await leads(t, [a.id, writer.id])
    const u = new URL(t.d.code())
    await page.goto(u.origin + '/p/' + a.project + '/i/' + a.intent + '?perf=1' + u.hash)
    await expect(page.locator('[data-conversation-list] [data-message]').last()).toBeVisible()
    await page.exposeFunction('painted', () => writeFile(join(dir, 'resume'), 'go'))
    const seen = card(page, 'tool', true)
    const posted = await t.d.api.post('/api/chat/post', { place: 'intent:' + a.intent, text: 'please ask_tool', to: 'agent:' + a.id, draft: crypto.randomUUID() })
    expect(posted.status).toBe(200)
    const view = await seen
    const row = one(main, "SELECT id,card,request,generation FROM approval WHERE agent_id=? AND state='pending' AND kind='tool' AND card=?", a.id, view.card)
    const raw = await t.d.api.get('/api/approvals/' + row.id + '/request')
    expect(raw.request).toMatchObject({ approval: row.id, seq: row.request, generation: row.generation })
    await until(([, k, n]) => k === 'saved' && n === '1')
    const outcome = JSON.parse(String(one(join(data, 'agents', 'machine.sqlite'), 'SELECT outcome FROM command WHERE seq=1').outcome))
    const message = one(main, "SELECT id,author,count(*) AS n FROM message WHERE text='queued message'")
    expect(message).toMatchObject({ author: writer.id, n: 1 })
    const { approval, generation, seq } = raw.request
    const sample = { view, row: { id: String(row.id), card: String(row.card), request: Number(row.request), generation: Number(row.generation) },
      request: { approval, generation, seq }, agent: a.id, heads: Object.fromEntries(heads),
      commands: [outcome], expected: [{ seq: 1, recorded: String(message.id) }] }
    writeFileSync(join(out, 'raw.json'), JSON.stringify(sample))
    return check(sample, events())
  } finally {
    await t.stop()
  }
}

test('a queued command and a history before the same usable approval', async ({ page }) => {
  test.skip(!process.env.APPROVAL)
  test.setTimeout(0)
  const root = mkdtempSync(join(tmpdir(), 'ap-'))
  const data = join(root, 'data')
  mkdirSync(join(root, 'home'))
  mkdirSync(OUT, { recursive: true })
  const out = mkdtempSync(join(OUT, 'approval-'))
  console.log(out)
  execFileSync(BINARY, ['seed', '--data', data, '--profile', 'small', '--seed', '1'])
  try {
    const run = await sample(page, data, out)
    expect(run.ahead).toBeGreaterThan(0)
    writeFileSync(join(out, 'checked.json'), JSON.stringify(run))
  } catch (e) {
    writeFileSync(join(out, 'failure.txt'), String(e))
    throw e
  } finally {
    writeFileSync(join(out, 'events'), readFileSync(join(data, 'measure', 'events')))
    rmSync(root, { recursive: true })
  }
})
