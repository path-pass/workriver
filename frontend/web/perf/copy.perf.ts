// Real commits and the first frame showing the corresponding row, on one clock.
import { expect, test, type Page } from '@playwright/test'
import { execFileSync, spawnSync } from 'node:child_process'
import { linkSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { writeFile } from 'node:fs/promises'
import { setTimeout as delay } from "node:timers/promises"
import { tmpdir, loadavg } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { BINARY, freePort, signIn } from '../e2e/daemon'
import { card, untilEvent } from './copyTrace'
import { prepare, start as restart, leads, feed, outcomes, writeSettings } from './approvalLoad'
import { arch, cpus, platform, release, totalmem } from 'node:os'
import { history } from './behind'
import { own, traffic } from './messages'
import { target, report, stats, p95, yearData } from './measure'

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
const shared = mode === 'output' && profile === 'year' ? process.env.OUTPUT_YEAR : undefined
const smoke = !!process.env.PERF_SMOKE
const rate = Number(process.env.RATE ?? 200)
if (mode === 'traffic' && rate !== 100 && rate !== 200) throw Error('expected RATE=100 or 200')
const count = Number(process.env.AGENTS ?? 0)
if (!Number.isInteger(count) || count < 0) throw Error('expected a non-negative AGENTS count')
const rows = Number(process.env.ROWS ?? (smoke ? 6000 : 216000))
const main = () => join(data, 'workriver.sqlite')
let heads = new Map<string, number>()
let scale: Record<string, unknown>

async function setup() {
  while (loadavg()[0] > 40) await delay(15000)
  const dir = shared ?? mkdtempSync(join(tmpdir(), 'cp-'))
  data = join(dir, 'data')
  mkdirSync(join(dir, 'home'))
  const seed = JSON.parse(shared ? readFileSync(join(dir, 'seed.json'), 'utf8') : execFileSync(BINARY, ['seed', '--data', data, '--profile', profile, '--seed', '1'], { encoding: 'utf8' }))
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
    if (mode === 'card') {
      // The machine has one sender. Whichever history it picks first must stop it.
      execFileSync('mkfifo', [trace(a.id)])
      for (const id of heads.keys()) if (id !== a.id) linkSync(trace(a.id), trace(id))
    }
    await start(a.id)
    if (mode === 'card') await expect.poll(() => existsSync(trace('held'))).toBe(true)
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
      if (lead && (mode !== 'traffic' || loadAuthor(lead.intent))) { a = lead; return true }
    }
    return false
  }, { timeout: 60_000 }).toBe(true)
}

async function finish() {
  if (t && !finished && t.dir === data) {
    finished = true
    await t.stop()
    if (!shared) rmSync(join(data, '..'), { recursive: true })
  }
}
test.beforeAll(async () => { if (mode && mode !== 'card' && mode !== 'resend') await setup() })
test.afterAll(async () => { if (mode && mode !== 'card' && mode !== 'resend') await finish() })

async function open(page: Page, output: boolean) {
  await signIn(page, t.d, { path: '/p/' + a.project + '/i/' + a.intent + '?perf=1' + (output ? '&view=agents&agent=' + a.id : '') })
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

const untilMark = (done: (event: string[]) => boolean) => untilEvent(trace('events'), done, t.exited)

async function reply(page: Page | undefined, previous?: string) {
  const hold = previous !== undefined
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
  function pair([time, , , seq]: string[]) {
    const commit = Number(time)
    const ms = seen.at - commit
    const source = one(join(data, 'agents', a.id, 'output.sqlite'), "SELECT value AS file,generation,body FROM meta,event WHERE key='file' AND seq=?", seq)
    const copied = one(join(data, 'output.sqlite'), 'SELECT file,generation,body FROM output WHERE agent_id=? AND file=? AND generation=? AND seq=?', a.id, String(source.file), String(source.generation), seq)
    expect(copied).toEqual(source)
    if (JSON.parse(String(source.body)).text !== text) throw Error('wrong reply body')
    match(seq, seen.id)
    const copy = events().find(([, k, id, n]) => k === 'copy' && id === a.id && Number(n) >= Number(seq))!
    const held = hold ? Number(events().find(([, k]) => k === 'released')![0]) - Math.max(commit, Number(readFileSync(trace('held')))) : 0
    return { agent: a.id, file: source.file, commit, seq, ms, copy: Number(copy[0]) - commit, draw: seen.at - Number(copy[0]), held }
  }
  const result = pair(mark()!)
  let control
  if (hold) {
    const wrong = events().find(([,k,id,n]) => k === 'source' && id === a.id && n === previous)!
    expect(() => pair(wrong)).toThrow('wrong reply body')
    control = { seq: wrong[3], commit: Number(wrong[0]), ms: seen.at - Number(wrong[0]) }
  }
  return { ...result, control }
}

test('calibrate commits and reject a wrong row', async ({ page, browserName }) => {
  test.skip(mode !== 'calibrate')
  await open(page, false)
  const message = await other(page)
  await open(page, true)
  const normal = await reply(page)
  const blocked = await reply(page, normal.seq)
  report({ item: 'calibration', browserName, message, normal, blocked, extra: blocked.ms - normal.ms, mismatch: 'rejected' })
  expect(blocked.control?.seq, 'previous reply paired against held frame').toBe(normal.seq)
  expect(blocked.control?.commit).toBe(normal.commit)
  expect(blocked.held).toBeGreaterThan(0)
  expect(blocked.copy).toBeGreaterThanOrEqual(blocked.held)
})

async function approval(page: Page | undefined, kind: string) {
  if (page) await open(page, false)
  let previous = 0
  if (!count) {
    const { head, file, generation: startNumber } = one(join(data, 'agents', a.id, 'output.sqlite'),
      "SELECT seq AS head,value AS file,generation FROM meta,event WHERE key='file' ORDER BY seq DESC LIMIT 1")
    previous = Number(head)
    const pos = one(join(data, 'output.sqlite'), 'SELECT seq FROM output_file WHERE agent_id=? AND file=? AND generation=?', a.id, String(file), String(startNumber))
    if (!pos || Number(pos.seq) < Number(head)) await untilMark(([,k,id,n]) => k === 'copy' && id === a.id && Number(n) >= Number(head))
  }
  const seen = page && card(page, kind)
  const posted = await post('please ask_' + kind, 'agent:' + a.id)
  expect(posted.status).toBe(200)
  const q = () => one(main(), "SELECT id,card,request,generation FROM approval WHERE agent_id=? AND state='pending' AND kind=? ORDER BY rowid DESC LIMIT 1", a.id, kind)
  // Only zero-backlog rounds share a trace. Skip earlier rounds before querying main.
  let afterPost = count > 0
  await untilMark(([,k,id]) => {
    if (k !== 'message') return false
    if (afterPost) return q()?.card === id
    afterPost = id === posted.body.message.id
    return false
  })
  if (count) await writeFile(trace(a.id), 'go')
  const view = seen && await seen
  if (!view) {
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
  // Use append order even when marks share a millisecond.
  const cardAt = log.findIndex(([,k,m]) => k === 'message' && m === row.card)
  expect(cardAt).toBeGreaterThanOrEqual(0)
  const arrived = Number(log[cardAt][0])
  const connected = Number(log.find(e => e[1] === 'connected')![0])
  const released = count ? Number(log.find(e => e[1] === 'released')![0]) : undefined
  if (count) {
    expect(log.slice(0, cardAt).filter(e => e[1] === 'copy' && heads.has(e[2])), 'history pages before card').toEqual([])
    expect(log.findIndex(e => e[1] === 'released')).toBeGreaterThan(cardAt)
  }
  const pages = log.slice(cardAt + 1).filter(([,k]) => k === 'copy')
  const at = pages.findIndex(([, , agent, n]) => agent === a.id && Number(n) >= Number(request))
  expect(at).toBeGreaterThanOrEqual(0)
  const ahead = pages.slice(0, at)
  const copied = Number(pages[at][0])
  const agents = new Set(ahead.map(e => e[2]).filter(agent => heads.has(agent))).size
  if (count) expect(agents).toBe(count)
  for (const [agent, head] of heads) {
    expect(pages.some(e => e[2] === agent && Number(e[3]) >= head), 'history unfinished: ' + agent).toBe(true)
  }
  expect(Number.isFinite(arrived) && (!view || view.ready >= copied)).toBeTruthy()
  const prior = one(join(data, 'agents', a.id, 'output.sqlite'), 'SELECT count(*) AS n,sum(length(CAST(body AS BLOB))) AS bytes FROM event WHERE seq<? AND seq>? AND kind<>\'frame\'', String(request), String(count ? heads.get(a.id)! - rows : previous))
  return { id, request, connected, toCardMs: arrived - connected, arrived, released, copied, ...view, ms: view ? view.ready - view.first : read - arrived, agents, ahead: ahead.filter(e => e[2] === a.id).length, prior }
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
  expect(samples.length, '14 not measured').toBeGreaterThanOrEqual(50)
  expect(p95(samples.map(s => s.ms)), '14 blocking tier').toBeLessThanOrEqual(2000)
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
  await untilMark(([, k, id]) => k === 'close' && id === 'close:' + thing_id)
  const commit = at('closing', String(thing_id))
  expect(sent()).toBeGreaterThanOrEqual(commit)
  return { id: thing_id, commit, ms: sent() - commit }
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

// A user's post without an @ creates a delivery to the channel owner.
// Use the other live teamlead of the small fixture, on its own held turn.
// As in tests/entry.rs, use its current generation only in this fresh seed.
function loadAuthor(exclude: string) {
  return one(main(), `SELECT a.id, a.intent_id, t.secret FROM agent a JOIN token t
    ON t.agent_id=a.id AND t.generation=a.generation
    WHERE a.role='teamlead' AND a.state='working' AND a.intent_id<>?
      AND t.kind='agent' AND t.ended_at IS NULL ORDER BY t.created_at DESC LIMIT 1`, exclude)
}

function writer() {
  const row = loadAuthor(a.intent)
  return { token: String(row.secret), place: 'intent:' + row.intent_id, author: String(row.id) }
}

async function load(start: number, seconds: number, source: ReturnType<typeof writer>) {
  const { sockets, started, assigned, sent, answered, ids, errors } = await traffic(t.d.origin, source, main(), start, seconds, rate)
  const writes = events().filter(([,k,id]) => k === 'message' && ids.has(id))
  expect(writes.length).toBe(ids.size)
  expect(new Set(writes.map(e => e[2])).size).toBe(ids.size)
  expect(writes.every(e => e.length === 6), 'per-message writer and COMMIT timings').toBe(true)
  const committed = writes.map(e => Number(e[0]) - start)
  const lastPost = writes.find(e => ids.get(e[2]) === started.length - 1)
  const buckets = (xs: number[]) => {
    const counts = Array<number>(seconds).fill(0)
    for (const x of xs) if (x >= 0 && x < seconds * 1000) counts[Math.floor(x / 1000)]++
    return counts
  }
  const inside = (xs: number[]) => buckets(xs).reduce((a,b) => a+b)
  const writer = (column: number) => stats(writes.map(e => Number(e[column]) / 1000))
  // Group waits by the post's start, including any that finish after the window.
  const thirds = [0, 1, 2].map(i => {
    const inThird = (ms: number) => Math.floor(ms * 3 / (seconds * 1000)) === i
    const waits = writes.filter(e => inThird(started[ids.get(e[2])!])).map(e => Number(e[3]) / 1000)
    return { started: started.filter(inThird).length, sent: sent.filter(inThird).length, committed: committed.filter(inThird).length,
      waitMs: waits.length ? stats(waits) : null }
  })
  const result = {
    sockets, seconds, rate, load: 'unaddressed', errors, actual: ids.size,
    // Fraction occupied by the load posts alone, through the last in-window commit.
    busy: writes.reduce((us, e, i) => us + (committed[i] < seconds * 1000 ? Number(e[4]) : 0), 0) / (seconds * 1e6),
    started: buckets(started), sent: buckets(sent), answered: buckets(answered), committed: buckets(committed),
    submitted: inside(started), during: inside(committed), replies: inside(answered),
    unsent: inside(started) - inside(sent), unanswered: inside(started) - inside(answered), uncommitted: inside(started) - inside(committed),
    lastAnswerAfterEndMs: Math.max(...answered) - seconds * 1000, last: Math.max(...committed),
    lastStart: Math.max(...started), thirds,
    lastPostToCommitMs: lastPost ? Number(lastPost[0]) - start - started[started.length - 1] : null,
    holdP95Us: writes.length >= 50 ? p95(writes.map(e => Number(e[4]))) : null,
    clientQueueMs: stats(assigned.map((x,i) => x - started[i])),
    submitToCommitMs: stats(writes.map((e,i) => committed[i] - started[ids.get(e[2])!])),
    sentToCommitMs: stats(writes.map((e,i) => committed[i] - sent[ids.get(e[2])!])),
    waitMs: writer(3), heldMs: writer(4), commitMs: writer(5),
  }
  console.log('writer', JSON.stringify(result))
  expect.soft(errors, 'load request errors').toEqual({})
  return result
}

function checkThroughput(w: Awaited<ReturnType<typeof load>>, window = 1) {
  const before = test.info().errors.length
  const scheduled = w.rate * w.seconds
  expect.soft(w.actual, 'posts written').toBe(scheduled)
  if (w.rate !== 200) return
  expect.soft(w.submitted, 'posts started in the window').toBe(scheduled)
  for (const part of w.thirds) {
    expect.soft(Math.abs(part.sent - w.rate * w.seconds / 3), 'sent per third').toBeLessThanOrEqual(1)
  }
  let pending = 0
  const outstanding = w.sent.map((sent, i) => (pending += sent - w.committed[i]))
  const third = Math.ceil(w.seconds / 3)
  const median = (counts: number[]) => {
    counts.sort((a, b) => a - b)
    const middle = (counts.length - 1) / 2
    return (counts[Math.floor(middle)] + counts[Math.ceil(middle)]) / 2
  }
  const growth = median(outstanding.slice(-third)) - median(outstanding.slice(0, third))
  expect.soft(growth, 'growth in median outstanding posts from first to last third').toBeLessThanOrEqual(1)
  console.log('item 20 writes, window', window, test.info().errors.length === before ? 'met' : 'missed', { growth })
}

test('main writes', async () => {
  test.skip(mode !== 'traffic')
  const source = writer()
  const result = await load(Date.now(), smoke ? 2 : 60, source)
  report({ item: rate === 200 ? 20 : '100/s comparison', browser: 'API', ...result })
  checkThroughput(result)
})

// Under load a fixed-length turn can end before the page draws its first
// working frame. Stop the held turn only after both observations.
async function messagePair(page: Page, end = Infinity) {
  const hold = mode === 'traffic' || mode === 'resend'
  const mine = await own(page, end, hold)
  const otherSession = Date.now() < end ? await other(page) : undefined
  if (hold && mine.id) {
    const { generation, turn } = (await t.d.api.get('/api/agents/' + a.id)).agent
    const stopped = await t.d.api.post('/api/agents/' + a.id + '/stop', { generation, turn })
    expect(stopped.status).toBe(200)
  }
  return { mine, otherSession }
}

test('messages on screen', async ({ page, browserName }) => {
  test.skip(!['messages','traffic'].includes(mode))
  test.setTimeout(0)
  const runs = []
  const batches = []
  const seconds = smoke ? 3 : 60
  const size = smoke ? 2 : mode === 'traffic' ? 50 : 53
  let end = Infinity
  const windows = []
  for (let i = 0; i < size; ) {
    let trafficRun
    const before = i
    try {
      if (i > 0) { await page.goto('about:blank'); await finish(); await setup() }
      await open(page, false)
      if (mode === 'traffic' && !smoke) {
        for (let warm = 0; warm < 3; warm++) {
          await idle()
          await messagePair(page)
        }
        await idle()
      }
      const source = mode === 'traffic' ? writer() : undefined
      const first = Date.now()
      if (source) {
        end = first + seconds * 1000
        trafficRun = load(first, seconds, source)
        void trafficRun.catch(() => {}) // Joined in finally, including its error.
      }
      const close = count ? await closeAnother() : undefined
      const batch = Math.min(size, i + (count ? 4 : size))
      for (; i < batch && Date.now() < end; i++) {
        if (mode !== 'traffic' || i > before) await idle(end)
        if (Date.now() >= end) break
        const { mine, otherSession } = await messagePair(page, end)
        const commit = mine.id ? Number(events().find(([,k,id]) => k === 'message' && id === mine.id)![0]) : undefined
        if (smoke || i >= 3 || mode === 'traffic') runs.push({ ...mine, end, commit: commit && commit - mine.start, other: otherSession?.ms, otherAt: otherSession?.at })
        if (mode === 'traffic' && (!otherSession || otherSession.at >= end)) break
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
    } finally {
      // Drain every POST before closing the service, even on a page failure.
      if (trafficRun) windows.push({ end, ...await trafficRun })
    }
    // Repeat a full minute on fresh data only if this one yielded a complete pair.
    if (mode === 'traffic' && (smoke || i === before)) break
  }
  const ownTimes = runs.flatMap(r => r.own !== undefined && r.start + r.own < r.end ? [r.own] : []).slice(0, 50)
  const progress = runs.flatMap(r => r.progress !== undefined && r.start + r.progress < r.end ? [r.progress] : []).slice(0, 50)
  const others = runs.flatMap(r => r.otherAt !== undefined && r.otherAt < r.end ? [r.other!] : []).slice(0, 50)
  report({ item: mode, browser: browserName, rows: count ? rows : 0, count, batches, windows, runs,
    own: ownTimes.length && stats(ownTimes), progress: progress.length && stats(progress), other: others.length && stats(others) })
  for (const [item, values, limit] of [[6, ownTimes, 200], [7, progress, 300], [9, others, 1000]] as const) {
    if (values.length < 50) {
      console.log('item', item, 'not measured', { samples: values.length })
      expect.soft(values.length, item + ' not measured').toBeGreaterThanOrEqual(50)
      continue
    }
    const ms = p95(values)
    console.log('item', item, ms <= limit ? 'met' : 'missed', { p95: ms, limit })
    expect.soft(ms, item + ' blocking tier').toBeLessThanOrEqual(limit)
  }
  for (const [i, w] of windows.entries()) checkThroughput(w, i + 1)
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

test('messages, close and one more command during resend', async ({ page, browserName }) => {
  test.skip(mode !== 'resend')
  test.setTimeout(0)
  const dir = mkdtempSync(join(tmpdir(), 'cp-'))
  data = join(dir, 'data')
  const out = process.env.SAMPLE_DIR!
  try {
    mkdirSync(join(dir, 'home'))
    execFileSync(BINARY, ['seed', '--data', data, '--profile', 'small', '--seed', '1'])
    const each = Number(process.env.COMMANDS)
    const batch = await prepare(data, out, count, each, false)
    const { writer, load, fifo } = batch
    heads = history(data, writer.id, count, rows, false, load.workers)
    writeFileSync(batch.log, '')
    writeFileSync(trace('resend'), '')
    fifo('resume')
    t = await restart(data)
    finished = false
    await Promise.race([measureTraffic(), t.exited!])
    async function measureTraffic() {
      await untilMark(([, k]) => k === 'walked')
      await leads(t, [batch.a.id, writer.id])
      a = (await t.d.api.get('/api/agents/' + batch.a.id)).agent
      await open(page, false)
      await writeFile(trace('resume'), 'go')
      await untilMark(([, k]) => k === 'saved')
      await untilMark(([, k, id, n]) => k === 'copy' && +n > heads.get(id)! - rows)
      const seq = count * each + 1
      const extra = await feed(t, writer, load.entries, 1)
      expect(extra.gaps).toEqual([])
      const close = await closeAnother()
      const pairs = []
      for (let i = 0; i < (smoke ? 4 : 53); i++) {
        await idle()
        const { mine, otherSession } = await messagePair(page)
        pairs.push({ ...mine, otherSession })
      }
      const waiting = new Map(heads)
      let saved = 0
      await untilMark(([, k, id, n]) => {
        if (k === 'left') throw Error('unexpected disconnect')
        if (k === 'saved') expect(+id).toBe(++saved)
        if (k === 'copy' && +n >= waiting.get(id)!) waiting.delete(id)
        return !waiting.size && saved === seq
      })
      const { commands, expected } = outcomes(data, load.entries)
      expect(commands).toEqual(expected)
      writeFileSync(join(out, 'traffic.json'), JSON.stringify({
        browserName, smoke, settings: writeSettings(trace()), platform: platform(), release: release(),
        arch: arch(), cpus: cpus().length, memory: totalmem(), heads: Object.fromEntries(heads), rows, count, each,
        begin: extra.start, received: extra.end, seq, close, pairs, commands, expected,
      }))
    }
  } finally {
    if (!finished) await t.stop()
    rmSync(dir, { recursive: true })
  }
})
