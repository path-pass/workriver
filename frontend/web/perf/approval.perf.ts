// Run a fresh seed for each card. The browser and both services use the same epoch.
import { expect, test, type Page } from '@playwright/test'
import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { writeFile } from 'node:fs/promises'
import { arch, cpus, platform, release, tmpdir, totalmem } from 'node:os'
import { join } from 'node:path'
import { writeSettings, workload, feed, outcomes, one, type Lead, start, leads } from './approvalLoad'
import { BINARY } from '../e2e/daemon'
import { OUT } from './measure'
import { card, untilEvent } from './copyTrace'
import { check } from './approvalCheck'
import { history } from './behind'

const count = Number(process.env.AGENTS ?? 1)
const rows = Number(process.env.ROWS ?? 6000)
const each = Number(process.env.COMMANDS ?? 10)
const mode = process.env.APPROVAL
const kind = process.env.KIND ?? 'tool'

async function sample(page: Page, data: string, out: string, decline: boolean) {
  const dir = join(data, 'measure')
  const log = join(dir, 'events')
  const main = join(data, 'workriver.sqlite')
  const until = (f: (e: string[]) => boolean) => untilEvent(log, f)
  const events = () => readFileSync(log, 'utf8').trim().split('\n').map(s => s.split(' '))
  const fifo = (name: string) => execFileSync('mkfifo', [join(dir, name)])
  mkdirSync(dir)
  // Keep appends outside the run unit’s private tmp even if the worker dies.
  writeFileSync(join(out, 'events'), '')
  symlinkSync(join(out, 'events'), log)
  fifo('cut')
  const setup = await start(data)
  let a: Lead, writer: Lead, load: Awaited<ReturnType<typeof workload>>
  try {
    expect(readFileSync(log, 'utf8')).toContain(' bound ')
    ;[a, writer] = await leads(setup)
    load = await workload(setup, writer, count, each, mode === 'output')
    await until(([, k]) => k === 'walked')
    await writeFile(join(dir, 'cut'), 'go')
    await until(([, k]) => k === 'left')
    await load.fill()
  } finally {
    await setup.stop()
  }
  rmSync(join(dir, 'cut'))
  writeFileSync(join(out, 'setup'), readFileSync(log))
  // Only live starts owe output. Other seed files can be finished already.
  const heads = history(data, a.id, count, rows, false, load.workers)
  writeFileSync(log, '')
  if (count) fifo('resume')
  const t = await start(data)
  try {
    await until(([, k]) => k === 'walked')
    const settings = writeSettings(dir)
    const meta = join(out, 'run.json')
    writeFileSync(meta, JSON.stringify({ ...JSON.parse(readFileSync(meta, 'utf8')), settings }))
    const scanned = new Set(events().filter(e => e[1] === 'scanned').map(e => e[2]))
    for (const id of heads.keys()) expect(scanned.has(id), 'missing start ' + id).toBeTruthy()
    await leads(t, [a.id, writer.id])
    const u = new URL(t.d.code())
    await page.goto(u.origin + '/p/' + a.project + '/i/' + a.intent + '?perf=1' + u.hash)
    await expect(page.locator('[data-conversation-list] [data-message]').last()).toBeVisible()
    const source = join(data, 'agents', a.id, 'output.sqlite')
    const { head, file } = one(source, "SELECT (SELECT max(seq) FROM event) AS head,value AS file FROM meta WHERE key='file'")
    const previous = count ? heads.get(a.id)! - rows : Number(head)
    if (!count) {
      const position = one(join(data, 'output.sqlite'), 'SELECT seq FROM output_file WHERE agent_id=? AND file=?', a.id, String(file))
      if (!position || Number(position.seq) < previous) await until(([, k, id, n]) => k === 'copy' && id === a.id && Number(n) >= previous)
    }
    const calibration = mode === 'calibrate'
    if (calibration && !decline) await page.exposeFunction('painted', () => writeFile(join(dir, 'resume'), 'go'))
    const reads: { at: number; id: string; status: number }[] = []
    page.on('response', response => {
      const hit = new URL(response.url()).pathname.match(/^\/api\/approvals\/([^/]+)\/request$/)
      if (hit) reads.push({ at: Date.now(), id: hit[1], status: response.status() })
    })
    const seen = !decline && card(page, kind, calibration)
    const posted = await t.d.api.post('/api/chat/post', { place: 'intent:' + a.intent, text: 'please ask_' + kind, to: 'agent:' + a.id, draft: crypto.randomUUID() })
    expect(posted.status).toBe(200)
    const pending = () => one(main, "SELECT id,card,request,generation FROM approval WHERE agent_id=? AND state='pending' AND kind=? ORDER BY rowid DESC LIMIT 1", a.id, kind)
    let after = false
    await until(([, k, id]) => {
      if (k !== 'message') return false
      if (after) return pending()?.card === id
      after = id === posted.body.message.id
      return false
    })
    const row = pending()
    writeFileSync(join(out, 'pending.json'), JSON.stringify(row))
    if (!seen) {
      const drawn = page.locator(`[data-message="${row.card}"]`)
      await expect(drawn.locator('[data-option="accept"]')).toBeDisabled({ timeout: 0 })
      const path = '/api/approvals/' + row.id
      const answer = page.waitForResponse(r => new URL(r.url()).pathname === path + '/answer')
      await drawn.locator('[data-option="decline"]').click()
      expect((await answer).ok()).toBeTruthy()
      for (;;) {
        const { approval } = await t.d.api.get(path)
        expect(approval).toMatchObject({ id: row.id, answers: [{ option: 'decline' }] })
        const { delivery } = approval.answers[0]
        if (approval.state !== 'pending') expect(approval).toMatchObject({ state: 'settled', settled_how: 'answered' })
        if (['waiting', 'begun'].includes(delivery.state)) continue
        expect(delivery).toMatchObject({ state: 'effect' })
        if (approval.state === 'pending') continue
        expect(one(join(data, 'output.sqlite'), 'SELECT seq FROM output WHERE agent_id=? AND file=? AND seq=?',
          a.id, String(file), String(row.request))).toBeUndefined()
        writeFileSync(join(out, 'decline.json'), JSON.stringify({ ...approval, settings }))
        await writeFile(join(dir, 'resume'), 'go')
        await until(([, k]) => k === 'released')
        return
      }
    }
    const backlog = load.entries.length
    if (count && !calibration) await writeFile(join(dir, 'resume'), 'go')
    const [view, supply] = await Promise.all([seen, mode === 'continuous'
      ? feed(t, writer, load.entries, each * Math.max(count, 1)) : undefined])
    expect(pending().id).toBe(row.id)
    expect(reads.some(r => r.id === row.id && r.status === 200)).toBeTruthy()
    const raw = await t.d.api.get('/api/approvals/' + row.id + '/request')
    const { approval, generation, seq } = raw.request
    if (kind === 'file') expect(raw.item.body.diff).toContain('approved.txt')
    for (const item of [raw.request, raw.item].filter(Boolean)) {
      const original = one(source, 'SELECT body,generation FROM event WHERE seq=?', String(item.seq))
      const copy = one(join(data, 'output.sqlite'), 'SELECT body,generation FROM output WHERE agent_id=? AND file=? AND seq=?', a.id, String(file), String(item.seq))
      expect(copy).toEqual(original)
      expect(JSON.parse(String(original.body))).toEqual(item.body)
    }
    const prior = one(source, "SELECT count(*) AS n,sum(length(CAST(body AS BLOB))) AS bytes FROM event WHERE seq<? AND seq>? AND kind<>'frame'", String(seq), String(previous))
    const waiting = new Map(heads)
    let saved = 0
    await until(([, k, id, n]) => {
      if (k === 'saved') saved = Number(id)
      if (k === 'copy' && Number(n) >= waiting.get(id)!) waiting.delete(id)
      return !waiting.size && saved === load.entries.length
    })
    const sample = { settings, kind, backlog, prior, supply, calibration, view, file, reads,
      row: { id: String(row.id), card: String(row.card), request: Number(row.request), generation: Number(row.generation) },
      request: { approval, generation, seq }, change: raw.item?.seq, agent: a.id, heads: Object.fromEntries(heads),
      ...outcomes(data, load.entries) }
    writeFileSync(join(out, 'commands.json'), JSON.stringify(load.entries))
    writeFileSync(join(out, 'raw.json'), JSON.stringify(sample))
    return { ...check(sample, events()), kind, backlog, prior }
  } finally {
    await t.stop()
  }
}

test('the same approval from first paint to usable during replay', async ({ page }) => measure(page, false))
if (mode === 'calibrate') test('decline takes effect before the request is copied', async ({ page }) => measure(page, true))

async function measure(page: Page, decline: boolean) {
  test.skip(!mode)
  expect(['tool', 'file']).toContain(kind)
  expect(['calibrate', 'output', 'mixed', 'continuous']).toContain(mode)
  expect(Number.isInteger(count) && count >= 0 && count <= 20 && (mode !== 'calibrate' || count > 0)).toBeTruthy()
  expect(Number.isInteger(rows) && rows >= 2 && Number.isInteger(each) && each > 0 && each % 10 === 0).toBeTruthy()
  test.setTimeout(0)
  const root = mkdtempSync(join(tmpdir(), 'ap-'))
  const data = join(root, 'data')
  mkdirSync(join(root, 'home'))
  mkdirSync(OUT, { recursive: true })
  const out = mkdtempSync(join(process.env.SAMPLE_DIR ?? OUT, 'approval-'))
  const started = Date.now()
  writeFileSync(join(out, 'run.json'), JSON.stringify({
    started, mode, decline, count, kind, rows, each, platform: platform(), release: release(), arch: arch(),
    cpus: cpus().length, memory: totalmem(), browser: page.context().browser()?.version(),
  }))
  console.log(out)
  execFileSync(BINARY, ['seed', '--data', data, '--profile', 'small', '--seed', '1'])
  try {
    const run = await sample(page, data, out, decline)
    if (run) {
      expect(run.agents).toBeLessThanOrEqual(count)
      expect(run.backlog).toBe(mode === 'output' ? 0 : count * each)
      expect(run.prior.n).toBeGreaterThanOrEqual(count ? rows : 0)
      expect(run.supply !== undefined).toBe(mode === 'continuous')
      if (run.kind === 'file') expect(run.fromConnectedMs.change).toBeLessThanOrEqual(run.fromConnectedMs.ready)
      writeFileSync(join(out, 'checked.json'), JSON.stringify({ ...run, elapsedMs: Date.now() - started }))
    }
    rmSync(join(out, 'pending.json'))
  } catch (e) {
    writeFileSync(join(out, 'failure.txt'), String(e))
    throw e
  } finally {
    rmSync(root, { recursive: true })
  }
}
