// Two measurements with a second machine service on this computer (perf.md 5): the size of a
// year's data (TWO=size), and the always-on machine used as usual while the second one sends what
// it kept, against the same set-up with nothing kept (TWO=page, drawn; TWO=service, read).
// Only raw samples are written here; tests/two.sh runs it and tests/two.mjs judges them.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { arch, cpus, platform, release, tmpdir, totalmem } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { randomUUID } from 'node:crypto'
import type { Page, Response } from '@playwright/test'
import type { ChatPage } from '../src/next/api/wire'
import { BINARY, daemon, marked, signIn, type Daemon } from '../e2e/daemon'
import { expect, test } from '../e2e/fixtures'
import { local, registered, SECOND, shown, teams, until, type Lead } from '../e2e/pair'
import { Link, Second } from '../e2e/second'
import { one, outcomes, workload, type Service } from './approvalLoad'
import { history } from './behind'
import { target, yearData } from './measure'
import { own } from './messages'
import { marks } from './twoTrace'

const kind = process.env.TWO
const out = process.env.SAMPLE_DIR!
const smoke = !!process.env.PERF_SMOKE
// Refused before anything is made: a part that is none, and another measurement's load.
assert(kind === undefined || ['size', 'page', 'service'].includes(kind), `TWO=${kind}: it is size, page or service`)
assert(!kind || !process.env.RESEND, 'RESEND is of another measurement: no command here carries a file')
/** The most a whole test takes; a wait that never ends is a failure, not a hang. */
const LIMIT = smoke ? 120_000 : 60 * 60_000
/** Before that, what a small sample may take to make its data: 101 s on a rented machine. */
const SEED = 5 * 60_000
const save = (name: string, x: object) => writeFileSync(join(out, name + '.json'), JSON.stringify({
  ...x, smoke, platform: platform(), release: release(), arch: arch(), cpus: cpus().length, memory: totalmem(),
}))

type Keep = <T>(start: (signal: AbortSignal) => Promise<T>, stop: (value: T) => Promise<void>) => Promise<T>
/** Everything taken is given back in reverse, whatever fails before or meanwhile (fixtures.ts,
 *  `keep`); where something would not end, `stuck` says so and its directory stays. */
function rig(keep: Keep) {
  let stuck = false
  let lost!: (e: Error) => void
  const gone = new Promise<never>((_, no) => (lost = no))
  gone.catch(() => {})
  return {
    stuck: () => stuck,
    keep: <T>(start: (signal: AbortSignal) => Promise<T>, stop: (value: T) => Promise<void>) =>
      keep(start, v => stop(v).catch(e => { stuck = true; console.error(String(e)); throw e })),
    /** Starts the second machine; until `leave` its end is a failure. */
    join(b: Second) {
      const child = (b.start(), b.child!)
      let asked = false
      child.once('exit', (code, signal) => { if (!asked) lost(new Error(`the second machine ended (${code ?? signal})`)) })
      return async () => { asked = true; await b.end() }
    },
    /** The work, or the first end of a service that nobody asked for. */
    run: <T>(services: Promise<never>, work: () => Promise<T>) => Promise.race([work(), gone, services]),
  }
}

// ---- a year's size ------------------------------------------------------------------------

/** Every table and index of a file: its rows, and its pages' bytes. An index's entries are its cells. */
function sizes(file: string) {
  const db = new DatabaseSync(file, { readOnly: true })
  try {
    const n = (sql: string) => Number(Object.values(db.prepare(sql).get()!)[0])
    const items = db.prepare(`SELECT d.name, coalesce(s.type,'table') AS type, coalesce(s.tbl_name,d.name) AS of, d.ncell AS cells, d.pgsize AS bytes
      FROM dbstat d LEFT JOIN sqlite_schema s ON s.name=d.name WHERE d.aggregate=TRUE ORDER BY d.pgsize DESC`).all()
      .map(({ cells, ...r }) => ({ ...r, rows: r.type === 'index' ? Number(cells) : n(`SELECT count(*) FROM "${r.name}"`) })) as { name: string; type: string; of: string; bytes: number; rows: number }[]
    return { bytes: n('PRAGMA page_count') * n('PRAGMA page_size'), page: n('PRAGMA page_size'), free: n('PRAGMA freelist_count'), items }
  } finally { db.close() }
}

/** Each history the machine holds: its rows, and how much of it the data service has. */
function histories(data: string) {
  const all = (file: string, sql: string) => {
    const db = new DatabaseSync(file, { readOnly: true })
    try { return db.prepare(sql).all() } finally { db.close() }
  }
  const agents = join(data, 'agents')
  const own = readdirSync(agents).filter(id => existsSync(join(agents, id, 'output.sqlite'))).flatMap(id => all(join(agents, id, 'output.sqlite'),
    `SELECT value AS file, generation, max(seq) AS seq, count(*) AS rows, sum(kind <> 'frame') AS sent FROM event, meta WHERE key = 'file' GROUP BY generation`)
    .map(r => ({ key: [id, r.file, r.generation].join(' '), seq: Number(r.seq), rows: Number(r.rows), sent: Number(r.sent) })))
  const there = (sql: string) => new Map(all(join(data, 'output.sqlite'), sql).map(r => [[r.agent_id, r.file, r.generation].join(' '), Number(r.n)]))
  return {
    own: own.reduce((n, h) => n + h.rows, 0),
    behind: () => {
      const at = there('SELECT agent_id, file, generation, seq AS n FROM output_file')
      return own.filter(h => (at.get(h.key) ?? 0) < h.seq).length
    },
    copied: () => {
      const at = there('SELECT agent_id, file, generation, count(DISTINCT seq) AS n FROM output GROUP BY 1, 2, 3')
      return { files: own.length, sent: own.reduce((n, h) => n + h.sent, 0), there: own.reduce((n, h) => n + (at.get(h.key) ?? 0), 0), wrong: own.filter(h => (at.get(h.key) ?? 0) !== h.sent).length }
    },
  }
}

if (kind === 'size') test('the size of a year', async ({ keep }) => {
  test.setTimeout(LIMIT + (smoke ? SEED : 0))
  const r = rig(keep)
  const profile = process.env.PROFILE ?? 'year'
  const dir = await r.keep(async () => mkdtempSync(join(tmpdir(), 'tw-')), async dir => { if (!r.stuck()) rmSync(dir, { recursive: true }) })
  const data = join(dir, 'data')
  mkdirSync(join(dir, 'home'))
  const from = Date.now()
  const seed = JSON.parse(execFileSync(BINARY, ['seed', '--data', data, '--profile', profile, '--seed', '1'], { encoding: 'utf8', timeout: smoke ? SEED : LIMIT }))
  if (smoke) test.setTimeout(Date.now() - from + LIMIT)
  if (profile === 'year') expect(yearData(data)).toBe(true)
  const files = ['workriver', 'output'].map(name => join(data, name + '.sqlite'))
  const wal = () => files.map(f => existsSync(f + '-wal') ? statSync(f + '-wal').size : 0)
  const h = histories(data)
  const before = h.behind()
  const t = await r.keep(() => target(data), t => t.stop())
  // One more of the four on record connects. The other two never do.
  const other = String(one(files[0]!, 'SELECT id FROM machine WHERE local=0 ORDER BY id LIMIT 1').id)
  const b = await r.keep(async () => new Second({ ...t.d, dir, data } as Daemon, other), b => b.end())
  const running = await r.run(t.exited!, async () => {
    const leave = r.join(b)
    await b.is(true)
    // The first history is left to the machine's first walk: connected is not yet copied.
    await expect.poll(h.behind, { timeout: 0, intervals: [100] }).toBe(0)
    const running = { wal: wal(), connected: (await t.d.api.get('/api/machines')).items.filter((m: { connected: boolean }) => m.connected).length }
    await leave()
    return running
  })
  await t.stop()
  const stopped = { wal: wal() }
  const count = Object.fromEntries(['project', 'machine', 'intent', 'line', 'task', 'finding', 'message', 'agent']
    .map(k => [k, Number(one(files[0]!, `SELECT count(*) AS n FROM "${k}"`).n)]))
  const [main, output] = files.map(sizes)
  const copy = { own: h.own, before, behind: h.behind(), ...h.copied() }
  // The control: a thousand known rows of a thousand bytes are seen, and nothing else moves.
  const db = new DatabaseSync(files[0]!)
  db.exec('CREATE TABLE control(x); WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<1000) INSERT INTO control SELECT zeroblob(1000) FROM n')
  db.close()
  save('size', { profile, seed: { seconds: seed.seconds, output_rows: seed.output_rows, output_files: seed.output_files }, count, copy, running, stopped, main, output, control: sizes(files[0]!) })
})

// ---- the always-on machine used while the second one catches up ------------------------------

type Left = { at: number; commands: number }
export type Sample = { send: number; other: number; from: Left; to: Left; rows: { from: number; to: number } }

async function day(keep: Keep, backlog: boolean, page?: Page) {
  const [count, rows, each] = [process.env.AGENTS, process.env.ROWS, process.env.COMMANDS].map(Number) as [number, number, number]
  const r = rig(keep)
  // Its directory stays when something in it would not end.
  const d = await r.keep(signal => daemon('empty', { apart: true, marks: true, edit: registered, signal },
    async dir => assert(!r.stuck(), `kept: ${dir}`)), d => d.stop())
  const b = await r.keep(async () => { const b = new Second(d, SECOND); marked(b.data); return b }, b => b.end())
  const settings = readFileSync(join(b.data, 'workriver.json'))
  const link = await r.keep(async () => new Link(b), l => l.end())
  await r.run(d.exited, async () => {
    let leave = r.join(b)
    await b.is(true)
    const [there, home] = await teams(d, [SECOND, await local(d)])
    // The kept commands go to the second machine's own port, as its agents send them.
    process.env.SAMPLE_PORT = new URL(JSON.parse(readFileSync(join(b.data, 'agents', there!.id, 'launch.json'), 'utf8')).daemon).port
    const load = await workload({ d, dir: d.data } as unknown as Service, there!, count, backlog ? each : 0, false)
    link.cut()
    await b.is(false)
    await load.fill()
    await leave()
    // It comes back by itself, not through this process: what is done here must not slow it.
    writeFileSync(join(b.data, 'workriver.json'), settings)
    const heads = Object.fromEntries(history(b.data, there!.id, backlog ? count : 0, rows, false, load.workers))

    const machine = join(b.data, 'agents', 'machine.sqlite')
    const left = (): Left => ({ commands: Number(one(machine, 'SELECT count(*) AS n FROM command WHERE outcome IS NULL').n), at: Date.now() })
    // Sending opens the message's thread: a second tab stays on the channel.
    const at = `/p/${home!.project}/i/${home!.intent}`
    const channel = await page?.context().newPage()
    if (page) await signIn(page, d, { path: at })
    await channel?.goto(d.origin + at)
    for (const p of [page, channel]) if (p) await expect(p.locator('[data-box]')).toBeEditable()
    const pair = async (hold = false) => {
      await quiet(d, home!)
      const from = left()
      const send = await sendOne(d, home!, page, hold)
      const other = await otherOne(d, home!, channel, hold)
      return { send: send.ms, other: other.ms, of: { send, other }, from, to: left() }
    }
    const before = left().commands
    assert.equal(before, backlog ? count * each : 0, 'the kept commands')
    // Two known holds, before anything is sent: each must be met, and be in its own number.
    const control = await pair(true)
    const began = Date.now()
    leave = r.join(b)
    if (backlog) {
      await until(d.data, 'the backlog is on its way', m => m[1] === 'copy' && m[2]! in heads && Number(m[3]) > heads[m[2]!]! - rows)
      await expect.poll(() => left().commands, { intervals: [50] }).toBeLessThan(before)
    } else await b.is(true)
    const taken: Awaited<ReturnType<typeof pair>>[] = []
    for (let i = 0; i < 3 + (smoke ? 7 : 50); i++) taken.push(await pair())

    // To the last row and the last command, whatever the samples say. Started again, an agent's
    // new rows (after `head`) can be stored before the end of its history: they do not count.
    const through = (events: string[][], id: string, at = Infinity) =>
      events.reduce((n, m) => m[1] === 'copy' && m[2] === id && Number(m[0]) <= at && Number(m[3]) <= heads[id]! ? Math.max(n, Number(m[3])) : n, 0)
    await expect.poll(() => {
      const events = marks(d.data)
      return left().commands + Object.entries(heads).filter(([id, head]) => through(events, id) < head).length
    }, { timeout: 0, intervals: [500] }).toBe(0)
    const drained = Date.now() - began
    const spent = await pair()
    const events = marks(d.data).filter(m => m[1] === 'copy' && m[2]! in heads)
    const behind = (at: number) => Object.entries(heads).reduce((n, [id, head]) => n + Math.min(rows, Math.max(0, head - through(events, id, at))), 0)
    const placed = (p: Awaited<ReturnType<typeof pair>>): Sample => ({ ...p, rows: { from: behind(p.from.at), to: behind(p.to.at) } })

    // The commands' results one by one, and each history's rows and its last one.
    const { commands, expected } = outcomes(d.data, load.entries, b.data)
    assert.deepEqual(commands, expected)
    for (const [id, head] of Object.entries(heads)) {
      const copy = one(join(d.data, 'output.sqlite'), 'SELECT count(*) AS n FROM output WHERE agent_id=? AND seq>? AND seq<=? AND part<=1', id, String(head - rows), String(head))
      assert.equal(copy.n, rows, `every row of ${id}`)
      const last = (file: string, table: string, more: string) => one(file, `SELECT body FROM ${table} WHERE seq=? ${more}`, String(head)).body
      assert.equal(last(join(d.data, 'output.sqlite'), 'output', `AND agent_id='${id}'`), last(join(b.data, 'agents', id, 'output.sqlite'), 'event', ''))
    }
    save(backlog ? 'backlog' : 'control', { read: page ? page.context().browser()!.browserType().name() : 'service', backlog, count,
      rows: backlog ? rows : 0, each: backlog ? each : 0, commands: load.entries.length, drained, held: HELD, control, spent: placed(spent), samples: taken.map(placed) })
  })
}

const HELD = 700
const wait = (ms: number) => new Promise<void>(ok => setTimeout(ok, ms))
const place = (l: Lead) => `intent:${l.intent}`
const conversation = (d: Daemon, l: Lead) => d.api.get<ChatPage>(`/api/chat?place=${place(l)}&limit=20`)

/** The agent, as long as it can still be used. */
async function agentOf(d: Daemon, l: Lead): Promise<{ state: string; generation: number; turn: number }> {
  const { agent } = await d.api.get(`/api/agents/${l.id}`)
  assert(!['lost', 'stopped'].includes(agent.state) && !agent.unusable_reason, `the agent is ${agent.state}: ${agent.unusable_reason}`)
  return agent
}
async function quiet(d: Daemon, l: Lead) {
  while ((await agentOf(d, l)).state !== 'idle') await wait(20)
}

/** A message's commit, and when its write was asked for: the commit's mark says how long it took. */
function written(d: Daemon, id: string) {
  const m = marks(d.data).filter(m => m[1] === 'message' && m[2] === id)
  assert.equal(m.length, 1, 'one commit of the message')
  const [at, , , waited, held] = m[0]!.map(Number)
  return { arrived: at! - (waited! + held!) / 1000, committed: at! }
}

/** The page's request for the message, and the first answer to the page that has it in progress. */
async function answers(got: Response[], id: string) {
  const at = (r: Response, k: 'requestStart' | 'responseEnd') => r.request().timing().startTime + r.request().timing()[k]
  let asked: number | null = null, answered: number | null = null
  for (const r of got) {
    if (await r.finished()) continue
    const body = await r.json().catch(() => null)
    const all: { id: string; delivery?: { word: string } }[] = body?.messages ?? body?.items ?? [body?.message]
    const m = all.find(m => m?.id === id)
    if (m && r.request().method() === 'POST') asked = at(r, 'requestStart')
    if (m?.delivery?.word === 'in_progress') answered = Math.min(answered ?? Infinity, at(r, 'responseEnd'))
  }
  return { asked, answered }
}

/** Item 8: from sending to "in progress", drawn or read. The turn is held meanwhile, then
 *  stopped. `hold`: nothing can be written until HELD after the request went out. Each time on
 *  the way is read from what is there afterwards: nothing more is asked while it runs. */
async function sendOne(d: Daemon, l: Lead, page?: Page, hold = false) {
  const before = (await agentOf(d, l)).turn
  const got: Response[] = []
  const keepOne = (r: Response) => void (/^\/api\/(chat|messages)\b/.test(new URL(r.url()).pathname) && got.push(r))
  page?.on('response', keepOne)
  const db = hold ? new DatabaseSync(join(d.data, 'workriver.sqlite')) : null
  db?.exec('PRAGMA busy_timeout=5000; BEGIN IMMEDIATE')
  const entered = Date.now()
  const out = hold ? page?.waitForRequest(r => new URL(r.url()).pathname === '/api/chat/post') : null
  const seen = page ? own(page, Infinity, true).then(o => ({ id: o.id!, sent: o.start, seen: o.start + o.progress! })) : readOne(d, l)
  let released: number | undefined
  if (db) {
    try { await out; await wait(HELD) } finally { released = Date.now(); db.exec('ROLLBACK'); db.close() }
  }
  const { id, sent, seen: end } = await seen
  page?.off('response', keepOne)
  // The mark can be read before the turn it opens is on record: stop that turn, not the one before.
  let agent
  do agent = await agentOf(d, l)
  while (agent.state !== 'working' || agent.turn === before)
  expect((await d.api.post(`/api/agents/${l.id}/stop`, { generation: agent.generation, turn: agent.turn })).status).toBe(200)
  const begun = Date.parse(String(one(join(d.data, 'workriver.sqlite'), 'SELECT begun_at FROM delivery WHERE thing_id=?', id).begun_at))
  return { ms: end - sent, id, sent, ...await answers(got, id), ...written(d, id), begun, seen: end, ...(hold ? { entered, released } : {}) }
}

async function readOne(d: Daemon, l: Lead) {
  const text = 'mine' + randomUUID().replaceAll('-', '') + ' hold', from = Date.now()
  const posted = d.api.post('/api/chat/post', { place: place(l), text, to: 'agent:' + l.id, draft: randomUUID() })
  for (;;) {
    const m = (await conversation(d, l)).messages.find(m => m.text === text)
    const seen = Date.now(), word = m?.delivery?.word
    if (word === 'in_progress') {
      const { status, body } = await posted
      assert(status === 200 && body.message.id === m!.id, 'another message was read')
      return { id: m!.id, sent: from, seen }
    }
    assert(!word || !['took_effect', 'did_not_take_effect'].includes(word), 'in progress not observed')
  }
}

/** Item 10: from the commit of a message of another session to the page, or a read, that has it.
 *  `hold`: the read that would have it is kept back until HELD after it was asked for. */
async function otherOne(d: Daemon, l: Lead, page?: Page, hold = false) {
  const text = 'other' + randomUUID().replaceAll('-', '')
  let release!: () => void, meet!: (at: number) => void
  const free = new Promise<void>(ok => (release = ok)), met = new Promise<number>(ok => (meet = ok))
  let stored!: () => void
  const posted = new Promise<void>(ok => (stored = ok))
  // A read counts as met once the message is there for it to have.
  const gate = async () => { await posted; meet(Date.now()); await free }
  if (page && hold) await page.route('**/api/chat?**', async r => { await gate(); await r.continue() })
  const look = async () => {
    for (;;) {
      if (hold) await gate()
      const m = (await conversation(d, l)).messages.find(m => m.text === text)
      if (m) return { at: Date.now(), id: m.id }
    }
  }
  const seen = page ? shown(page, '[data-conversation-list] [data-message]', 'message', text) : look()
  const sent = await d.api.post('/api/chat/post', { place: place(l), text, draft: randomUUID() })
  expect(sent.status).toBe(200)
  stored()
  let entered: number | undefined, released: number | undefined
  if (hold) { entered = await met; await wait(HELD); released = Date.now(); release() }
  const { at, id } = await seen
  if (page && hold) await page.unrouteAll({ behavior: 'wait' })
  assert.equal(id, sent.body.message.id, 'another message was read')
  const { committed } = written(d, id)
  return { ms: at - committed, id, committed, seen: at, ...(hold ? { entered, released } : {}) }
}

for (const backlog of [false, true]) {
  const name = backlog ? 'the always-on machine while the second sends what it kept' : 'the always-on machine with nothing kept'
  if (kind === 'page') test(`${name}, on screen`, async ({ keep, page }) => { test.setTimeout(LIMIT); await day(keep, backlog, page) })
  if (kind === 'service') test(`${name}, read`, async ({ keep }) => { test.setTimeout(LIMIT); await day(keep, backlog) })
}
