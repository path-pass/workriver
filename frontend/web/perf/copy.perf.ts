// Real commits and the first frame showing the corresponding row, on one clock.
import { expect, test, type Page } from '@playwright/test'
import { execFileSync, spawnSync } from 'node:child_process'
import { closeSync, openSync, readSync, watch, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { writeFile } from 'node:fs/promises'
import { setTimeout as delay } from "node:timers/promises"
import { tmpdir, loadavg } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { BINARY, freePort } from '../e2e/daemon'
import { history } from './behind'
import { own, traffic } from './messages'
import { target, report, stats, yearData } from './measure'

let t: Awaited<ReturnType<typeof target>>
let data: string
let finished = true
type Lead = { id: string; project: string; intent: string; role: string; generation: number; situation: { row: string }; waits: { held: unknown; waiting: number }; unusable_reason: string | null }
let a: Lead
const trace = (...parts: string[]) => join(data, 'measure', ...parts)
const events = () => readFileSync(trace('events'), 'utf8').trim().split('\n').map(s => s.split(' '))
const post = (text: string, to: string | null = null) => t.d.api.post('/api/chat/post', { place: 'intent:' + a.intent, text, to, draft: crypto.randomUUID() })
function one(path: string, sql: string, ...args: string[]) {
  const db = new DatabaseSync(path, { readOnly: true })
  try { return db.prepare(sql).get(...args)! } finally { db.close() }
}

const mode = process.env.COPY ?? ''
const profile = process.env.PROFILE ?? 'small'
const smoke = !!process.env.PERF_SMOKE
const count = Number(process.env.AGENTS ?? 0)
if (!Number.isInteger(count) || count < 0) throw Error('expected a non-negative AGENTS count')
const rows = Number(process.env.ROWS ?? (smoke ? 6000 : 216000))
const main = () => join(data, 'workriver.sqlite')
let heads = new Map<string, number>()
let scale: Record<string, unknown>

async function setup() {
  while (loadavg()[0] > 40) await delay(15000)
  const dir = mkdtempSync(join(tmpdir(), 'cp-'))
  data = join(dir, 'data')
  mkdirSync(join(dir, 'home'))
  const seed = JSON.parse(execFileSync(BINARY, ['seed', '--data', data, '--profile', profile, '--seed', '1'], { encoding: 'utf8' }))
  scale = { profile, seconds: seed.seconds, files: seed.output_files, rows: seed.rows }
  if (profile === 'year') {
    expect(yearData(data)).toBe(true)
    scale.channel = one(main(), `SELECT max(n) AS longest, sum(n>10000) AS over10k
      FROM (SELECT count(*) n FROM message WHERE intent_id IS NOT NULL AND thread_root IS NULL GROUP BY intent_id)`)
  }
  mkdirSync(trace())
  await start()
  if (count) {
    await t.stop()
    heads = history(data, a.id, count, rows)
    await start(a.id)
  }
}

async function start(id?: string) {
  writeFileSync(trace('events'), '')
  const port = await freePort()
  expect(port).not.toBe(47820)
  if (process.platform === 'darwin') expect(spawnSync('lsof', ['-nP', '-iTCP:' + port]).status).toBe(1)
  t = await target(data, port)
  finished = false
  await expect.poll(async () => {
    for (const p of (await t.d.api.get('/api/projects')).items) {
      const agents: Lead[] = (await t.d.api.get('/api/agents?project=' + p.id + '&state=live')).items
      const lead = agents.find(x => (!id || x.id === id) && x.role === 'teamlead' && x.intent && x.situation.row === 'idle' && x.unusable_reason === null && x.waits.held === null && !x.waits.waiting)
      if (lead) { a = lead; return true }
    }
    return false
  }, { timeout: 60_000 }).toBe(true)
}

async function finish() {
  if (t && !finished && t.dir === data) {
    finished = true
    await t.stop()
    rmSync(join(data, '..'), { recursive: true })
  }
}
test.beforeAll(async () => { if (mode && mode !== 'card') await setup() })
test.afterAll(async () => { if (mode && mode !== 'card') await finish() })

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
  return { id: seen.id, at: seen.at, ms: seen.at - Number(marks[0][0]) }
}

// Observe the successful commit before asking for exactly this row. Watch
// before checking so the notification cannot be lost between check and wait.
function untilMark(done: (event: string[]) => boolean) {
  return new Promise<void>((resolve, reject) => {
    const path = trace('events')
    const fd = openSync(path, 'r')
    const buffer = Buffer.alloc(16384)
    let partial = ''
    const changes = watch(path, read)
    function read() {
      try {
        for (;;) {
          const n = readSync(fd, buffer)
          if (!n) return
          const lines = (partial + buffer.toString('utf8', 0, n)).split('\n')
          partial = lines.pop()!
          for (const line of lines) {
            const event = line.split(' ')
            if (['failed', 'retry'].includes(event[1])) throw Error(line)
            if (done(event)) {
              changes.close()
              closeSync(fd)
              return resolve()
            }
          }
        }
      } catch (e) { changes.close(); closeSync(fd); reject(e) }
    }
    read()
  })
}

async function reply(page: Page | undefined, hold = false) {
  const text = 'trace' + crypto.randomUUID().replaceAll('-', '')
  const frame = page && drawn(page, text, true)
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
  if (!frame) {
    let seq = Infinity
    await untilMark(([,k,id,n,word]) => {
      if (k === 'source' && id === a.id && word === text) seq = Number(n)
      return k === 'copy' && id === a.id && Number(n) >= seq
    })
  }
  const seen = frame ? await frame : await (async () => {
    // row= reads the original with its frame. Only the regular page reads the copy.
    const r = await t.d.api.get('/api/agents/' + a.id + '/output?limit=50')
    const at = Date.now()
    expect(r.stopped).toBeFalsy()
    const item = r.items.find((x: { seq: number }) => x.seq === Number(mark()![3]))
    expect(item.body.text).toBe(text)
    return { at, id: String(item.seq) }
  })()
  const [commit, , , seq] = mark()!
  match(seq, seen.id)
  expect(() => match(seq, String(Number(seen.id) + 1))).toThrow('wrong row')
  const source = one(join(data, 'agents', a.id, 'output.sqlite'), "SELECT value AS file,body FROM meta,event WHERE key='file' AND seq=?", seq)
  expect(JSON.parse(String(source.body)).text).toBe(text)
  const copied = one(join(data, 'output.sqlite'), 'SELECT file,body FROM output WHERE agent_id=? AND seq=?', a.id, seq)
  expect(copied).toEqual(source)
  const copy = events().find(([, k, id, n]) => k === 'copy' && id === a.id && Number(n) >= Number(seq))!
  const held = hold ? Number(events().find(([, k]) => k === 'released')![0]) - Math.max(Number(commit), Number(readFileSync(trace('held')))) : 0
  return { agent: a.id, file: source.file, commit: Number(commit), seq, ms: seen.at - Number(commit), copy: Number(copy[0]) - Number(commit), draw: seen.at - Number(copy[0]), held }
}

test('calibrate commits and reject a wrong row', async ({ page, browserName }) => {
  test.skip(mode !== 'calibrate')
  await open(page, false)
  const message = await other(page)
  await open(page, true)
  const normal = await reply(page)
  const blocked = await reply(page, true)
  report({ item: 'calibration', browserName, message, normal, blocked, extra: blocked.ms - normal.ms, mismatch: 'rejected' })
  expect(blocked.held).toBeGreaterThan(0)
  expect(blocked.copy).toBeGreaterThanOrEqual(blocked.held)
})

function card(page: Page, kind: string) {
  return page.evaluate(kind => new Promise<{ card: string; first: number; ready: number }>((ok, fail) => {
    const existing = new Set([...document.querySelectorAll('[data-message]')].map(e => e.getAttribute('data-message')))
    let first: number | undefined
    let id: string | undefined
    const look = () => {
      const e = [...document.querySelectorAll('[data-card="approval"]')].find(e => {
        const m = e.closest<HTMLElement>('[data-message]')!.dataset.message
        return !existing.has(m!) && (!id || m === id) && e.querySelector('[data-ask="' + kind + '"]')
      })
      if (!e && id) return fail(Error('pending card disappeared: ' + id))
      if (e) {
        const button = e.querySelector<HTMLButtonElement>('[data-options] button')
        const r = button?.getBoundingClientRect()
        const visible = r && button?.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2))
        const box = e.getBoundingClientRect()
        if (box.height && e.contains(document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2))) {
          first ??= Date.now()
          id = e.closest<HTMLElement>('[data-message]')!.dataset.message!
        }
        if (first !== undefined && id && visible && button) {
          if (!button.disabled && e.querySelector(kind === 'file' ? '[data-change=""]' : '[data-tool]')) return ok({ card: id, first, ready: Date.now() })
        }
      }
      requestAnimationFrame(look)
    }
    requestAnimationFrame(look)
  }), kind)
}

async function approval(page: Page | undefined, kind: string) {
  if (page) await open(page, false)
  let previous = 0
  if (!count) {
    const { head, file } = one(join(data, 'agents', a.id, 'output.sqlite'),
      "SELECT (SELECT max(seq) FROM event) AS head,value AS file FROM meta WHERE key='file'")
    previous = Number(head)
    const pos = one(join(data, 'output.sqlite'), 'SELECT seq FROM output_file WHERE agent_id=? AND file=?', a.id, String(file))
    if (!pos || Number(pos.seq) < Number(head)) await untilMark(([,k,id,n]) => k === 'copy' && id === a.id && Number(n) >= Number(head))
  }
  const start = events().length
  const seen = page && card(page, kind)
  const posted = await post('please ask_' + kind, 'agent:' + a.id)
  expect(posted.status).toBe(200)
  const q = () => one(main(), "SELECT id,card,request,generation FROM approval WHERE agent_id=? AND state='pending' AND kind=? ORDER BY rowid DESC LIMIT 1", a.id, kind)
  const view = seen && await seen
  if (!view) {
    await untilMark(([,k]) => k === 'message' && !!q())
    const seq = Number(q().request)
    await untilMark(([,k,id,n]) => k === 'copy' && id === a.id && Number(n) >= seq)
  }
  const row = q()
  const { id, request, generation } = row
  const url = '/api/approvals/' + id + '/request'
  if (view) match(String(row.card), view.card)
  const raw = await t.d.api.get(url)
  const read = Date.now()
  expect(raw.request).toMatchObject({ approval: id, seq: request, generation })
  if (kind === 'file') expect(raw.item.body.diff).toContain('approved.txt')
  if (heads.size) await expect.poll(() => {
    const end = new Map(events().filter(e => e[1] === 'copy').map(e => [e[2], Number(e[3])]))
    return [...heads].every(([agent, head]) => (end.get(agent) ?? 0) >= head)
  }, { timeout: 120000 }).toBe(true)
  const log = events()
  expect(log.filter(([,k]) => ['failed','retry'].includes(k))).toEqual([])
  const pages = log.filter(([,k]) => k === 'copy')
  const at = pages.findIndex(([, , agent, n]) => agent === a.id && Number(n) >= Number(request))
  expect(at).toBeGreaterThanOrEqual(0)
  const ahead = pages.slice(0, at)
  const arrived = Number(log.find(([,k,m]) => k === 'message' && m === row.card)![0])
  const copied = Number(pages[at][0])
  const agents = new Set(ahead.map(e => e[2]).filter(agent => heads.has(agent))).size
  if (count) expect(agents).toBe(count)
  for (const [agent, head] of heads) {
    expect(pages.some(e => e[2] === agent && Number(e[3]) >= head), 'history unfinished: ' + agent).toBe(true)
  }
  expect(Number.isFinite(arrived) && (!view || view.ready >= copied)).toBeTruthy()
  const prior = one(join(data, 'agents', a.id, 'output.sqlite'), 'SELECT count(*) AS n,sum(length(CAST(body AS BLOB))) AS bytes FROM event WHERE seq<? AND seq>? AND kind<>\'frame\'', String(request), String(count ? heads.get(a.id)! - rows : previous))
  return { id, request, arrived, copied, ...view, ms: view ? view.ready - view.first : read - arrived, agents, ahead: ahead.filter(e => e[2] === a.id && (count || Number(e[0]) >= Number(log[start][0]))).length, prior }
}

async function cards(page?: Page) {
  test.setTimeout(0) // The external run owns the measurement deadline.
  const kind = process.env.KIND ?? 'tool'
  const n = smoke ? 1 : count === 20 ? 5 : 53
  const runs = []
  try {
    for (let i = 0; i < n; i++) {
      if (count || !i) await setup()
      else await idle()
      const r = await approval(page, kind)
      if (n !== 53 || i >= 3) runs.push(r)
      console.log('round', i, JSON.stringify(r))
      if (page) await page.goto('about:blank')
      if (count) await finish()
      else expect((await t.d.api.post('/api/approvals/' + r.id + '/answer', { option: 'decline' })).status).toBe(200)
    }
  } finally { if (t && !finished) await finish() }
  report({ item: 'approval', kind, browser: page?.context().browser()?.browserType().name() ?? 'API', count, rows: count ? rows : 0, runs, ms: stats(runs.map(r => r.ms)) })
}

test('card paint to accept', async ({ page }) => {
  test.skip(mode !== 'card')
  await cards(page)
})
test('request to whole read', async () => {
  test.skip(mode !== 'card')
  await cards()
})

// A sample starts only with the intended recipient free.
async function idle(end = Infinity) {
  await expect.poll(async () => {
    const x = (await t.d.api.get('/api/agents/' + a.id)).agent as Lead
    return Date.now() >= end || x.situation.row === 'idle' && x.waits.held === null && !x.waits.waiting
  }, { timeout: 0 }).toBe(true)
}

async function outputSamples(page?: Page) {
  if (page) await open(page, true)
  const samples = []
  for (let i = 0; i < (smoke ? 2 : 53); i++) {
    await idle()
    const r = await reply(page)
    if (smoke || i >= 3) samples.push(r)
  }
  const ms = stats(samples.map(s => s.ms))
  report({ item: 14, browser: page?.context().browser()?.browserType().name() ?? 'API', profile, scale, ms, samples,
    copy: stats(samples.map(s => s.copy)), draw: stats(samples.map(s => s.draw)) })
}

test('output paint', async ({ page }) => {
  test.skip(mode !== 'output')
  await outputSamples(page)
})
test('output read', async () => {
  test.skip(mode !== 'output')
  await outputSamples()
})

async function closeAnother() {
  const recipient = (await t.d.api.get('/api/agents?project=' + a.project + '&state=live')).items
    .find((x: Lead) => x.role === 'manager' && x.situation.row === 'idle')
  expect(recipient, 'another bound agent').toBeTruthy()
  const answer = await t.d.api.post('/api/agents/' + recipient.id + '/close', { generation: recipient.generation })
  expect(answer.status).toBe(200)
  expect(answer.body.closing).toBe('waits')
  const { thing_id } = one(main(), "SELECT thing_id FROM delivery WHERE kind='close' AND agent_id=? AND generation=?", recipient.id, String(recipient.generation))
  const at = (k: string, key: string) => Number(events().find(([,kind,id]) => kind === k && key === id)?.[0])
  const sent = () => at('close', 'close:' + thing_id)
  await expect.poll(sent).toBeGreaterThan(0)
  const commit = at('closing', String(thing_id))
  expect(sent()).toBeGreaterThanOrEqual(commit)
  return { commit, ms: sent() - commit }
}

async function overlap() {
  await expect.poll(() => {
    const latest = new Map(events().filter(e => e[1] === 'copy').map(e => [e[2], Number(e[3])]))
    return [...heads].every(([id, head]) => (latest.get(id) ?? 0) >= head)
  }, { timeout: 300_000 }).toBe(true)
  const log = events()
  const pages = log.filter(([,k,id]) => k === 'copy' && heads.has(id))
  const last = Math.max(...[...heads].map(([agent, head]) => Number(pages.find(e => e[2] === agent && Number(e[3]) >= head)![0])))
  const first = Number(pages[0][0])
  const lag = (at: number) => [...heads].reduce((n, [id, head]) => {
    const pos = pages.findLast(e => e[2] === id && Number(e[0]) <= at)
    return n + Math.max(0, pos ? head - Number(pos[3]) : rows)
  }, 0)
  expect(log.filter(([,k]) => ['failed','retry'].includes(k))).toEqual([])
  const connected = Number(log.find(e => e[1] === 'connected')?.[0])
  return { first, last, lag, pages, catchUpMs: last - connected }
}

async function load(start: number, seconds: number, token: string) {
  const { sockets, started, assigned, sent, answered, ids, errors } = await traffic(t.d.origin, token, main(), a.project, start, seconds)
  const writes = events().filter(([,k,id]) => k === 'message' && ids.has(id))
  expect(writes.length).toBe(ids.size)
  expect(new Set(writes.map(e => e[2])).size).toBe(ids.size)
  expect(writes.every(e => e.length === 6), 'per-message writer and COMMIT timings').toBe(true)
  const committed = writes.map(e => Number(e[0]) - start)
  const buckets = (xs: number[]) => {
    const counts = Array<number>(seconds).fill(0)
    for (const x of xs) if (x >= 0 && x < seconds * 1000) counts[Math.floor(x / 1000)]++
    return counts
  }
  const inside = (xs: number[]) => buckets(xs).reduce((a,b) => a+b)
  const writer = (column: number) => stats(writes.map(e => Number(e[column]) / 1000))
  const result = {
    sockets, seconds, errors, actual: ids.size,
    started: buckets(started), sent: buckets(sent), answered: buckets(answered), committed: buckets(committed),
    submitted: inside(started), during: inside(committed), replies: inside(answered),
    unsent: inside(started) - inside(sent), unanswered: inside(started) - inside(answered), uncommitted: inside(started) - inside(committed),
    lastAnswerAfterEndMs: Math.max(...answered) - seconds * 1000, last: Math.max(...committed),
    clientQueueMs: stats(assigned.map((x,i) => x - started[i])),
    submitToCommitMs: stats(writes.map((e,i) => committed[i] - started[ids.get(e[2])!])),
    sentToCommitMs: stats(writes.map((e,i) => committed[i] - sent[ids.get(e[2])!])),
    waitMs: writer(3), heldMs: writer(4), commitMs: writer(5),
  }
  console.log('writer', JSON.stringify(result))
  expect(errors).toEqual({})
  expect(ids.size).toBe(200 * seconds)
  return result
}

test('main writes', async () => {
  test.skip(mode !== 'traffic')
  const token = await t.auth!()
  report({ item: 20, browser: 'API', ...await load(Date.now(), smoke ? 2 : 60, token) })
})

test('messages on screen', async ({ page, browserName }) => {
  test.skip(!['messages','traffic'].includes(mode))
  test.setTimeout(0)
  const runs = []
  const batches = []
  const seconds = smoke ? 3 : 60
  const size = smoke ? 2 : mode === 'traffic' ? 50 : 53
  let end = Infinity
  let trafficRun
  try {
    for (let i = 0; i < size; ) {
      if (i > 0) { await page.goto('about:blank'); await finish(); await setup() }
      await open(page, false)
      if (mode === 'traffic' && !smoke) {
        for (let warm = 0; warm < 3; warm++) {
          await idle()
          await own(page)
          await other(page)
        }
        await idle()
      }
      const token = await t.auth!()
      const first = Date.now()
      if (mode === 'traffic') {
        end = first + seconds * 1000
        trafficRun = load(first, seconds, token)
        void trafficRun.catch(() => {}) // Joined in finally, including its error.
      }
      const close = count ? await closeAnother() : undefined
      const batch = Math.min(size, i + (count ? 4 : size))
      for (; i < batch && Date.now() < end; i++) {
        if (mode !== 'traffic' || i) await idle(end)
        if (Date.now() >= end) break
        const mine = await own(page, end)
        const otherSession = Date.now() < end ? await other(page) : undefined
        const commit = mine.id ? Number(events().find(([,k,id]) => k === 'message' && id === mine.id)![0]) : undefined
        if (smoke || i >= 3 || mode === 'traffic') runs.push({ ...mine, commit: commit && commit - mine.start, other: otherSession?.ms, otherAt: otherSession?.at })
      }
      if (count) {
        const last = Date.now()
        const h = await overlap()
        const pages = h.pages.filter(e => Number(e[0]) > first && Number(e[0]) < last).length
        expect(h.first).toBeLessThanOrEqual(first)
        expect(pages).toBeGreaterThan(0)
        expect(h.last).toBeGreaterThanOrEqual(last)
        batches.push({ pages, close, catchUpMs: h.catchUpMs, rowsBehindAtClose: h.lag(close!.commit), rowsBehindAtEnd: h.lag(last), caughtUpAfterMs: h.last - last })
      }
      if (Date.now() >= end) break
    }
  } finally {
    // A page failure or the end of the window must never close the service
    // on an outstanding load request.
    await trafficRun
  }
  const loadResult = await trafficRun
  const ownTimes = runs.flatMap(r => r.own !== undefined && r.start + r.own < end ? [r.own] : [])
  const progress = runs.flatMap(r => r.progress !== undefined && r.start + r.progress < end ? [r.progress] : [])
  const others = runs.flatMap(r => r.otherAt !== undefined && r.otherAt < end ? [r.other!] : [])
  report({ item: mode, browser: browserName, rows: count ? rows : 0, count, batches, load: loadResult, runs,
    windowEnd: mode === 'traffic' ? end : undefined,
    own: ownTimes.length && stats(ownTimes), progress: progress.length && stats(progress), other: others.length && stats(others) })
})

test('short message and close during catch-up', async () => {
  test.skip(mode !== 'overlap')
  const before = Date.now()
  const close = await closeAnother()
  const sent = Date.now()
  const r = await post('short reply', 'agent:' + a.id)
  expect(r.status).toBe(200)
  const done = Date.now()
  const h = await overlap()
  const commit = Number(events().find(([,k,id]) => k === 'message' && id === r.body.message.id)![0])
  expect(h.first).toBeLessThanOrEqual(before)
  expect(h.last).toBeGreaterThanOrEqual(done)
  expect(h.pages.some(e => Number(e[0]) > before && Number(e[0]) < done)).toBeTruthy()
  report({ item: 'overlap', count, rows, close, sentToCommit: commit - sent, sentToAnswer: done - sent,
    rowsBehindAtClose: h.lag(close.commit), rowsBehindAtPost: h.lag(commit), catchUpMs: h.catchUpMs, remainingMs: h.last - done })
})
