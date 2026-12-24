// Two measurements with a second machine service on this computer (perf.md 5): the size of a
// year's data (TWO=size), and the always-on machine used as usual while the second one sends a
// day it kept (TWO=day), against the same set-up with nothing kept. Only raw samples are
// written here; perf/twoReport.ts judges them.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { arch, cpus, platform, release, tmpdir, totalmem } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { randomUUID } from 'node:crypto'
import { expect, test, type Page } from '@playwright/test'
import type { ChatPage } from '../src/next/api/wire'
import { BINARY, daemon, marked, signIn, type Daemon } from '../e2e/daemon'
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
const save = (name: string, x: object) => writeFileSync(join(out, name + '.json'), JSON.stringify({
  ...x, smoke, platform: platform(), release: release(), arch: arch(), cpus: cpus().length, memory: totalmem(),
}))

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

test('the size of a year', async () => {
  test.skip(kind !== 'size')
  test.setTimeout(0)
  const profile = process.env.PROFILE ?? 'year'
  const dir = mkdtempSync(join(tmpdir(), 'tw-'))
  const data = join(dir, 'data')
  mkdirSync(join(dir, 'home'))
  const seed = JSON.parse(execFileSync(BINARY, ['seed', '--data', data, '--profile', profile, '--seed', '1'], { encoding: 'utf8' }))
  if (profile === 'year') expect(yearData(data)).toBe(true)
  const files = ['workriver', 'output'].map(name => join(data, name + '.sqlite'))
  const wal = () => files.map(f => existsSync(f + '-wal') ? statSync(f + '-wal').size : 0)
  const t = await target(data)
  let running
  try {
    // One more of the four on record connects. The other two never do.
    const other = String(one(files[0]!, 'SELECT id FROM machine WHERE local=0 ORDER BY id LIMIT 1').id)
    const b = new Second({ ...t.d, dir, data } as Daemon, other)
    try {
      await b.connect()
      running = { wal: wal(), connected: (await t.d.api.get('/api/machines')).items.filter((m: { connected: boolean }) => m.connected).length }
    } finally { await b.end() }
  } finally { await t.stop() }
  expect(running.connected).toBe(2)
  const count = Object.fromEntries(['project', 'machine', 'intent', 'line', 'task', 'finding', 'message', 'agent']
    .map(k => [k, Number(one(files[0]!, `SELECT count(*) AS n FROM "${k}"`).n)]))
  const [main, output] = files.map(sizes)
  // The control: a thousand known rows of a thousand bytes are seen, and nothing else moves.
  const db = new DatabaseSync(files[0]!)
  db.exec('CREATE TABLE control(x); WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<1000) INSERT INTO control SELECT zeroblob(1000) FROM n')
  db.close()
  save('size', { profile, seed: { seconds: seed.seconds, output_rows: seed.output_rows, output_files: seed.output_files }, count, running,
    stopped: { wal: wal() }, main, output, control: sizes(files[0]!) })
  rmSync(dir, { recursive: true })
})

// ---- the always-on machine used while the second one catches up ------------------------------

type Left = { at: number; commands: number }
export type Sample = { send: number; other: number; from: Left; to: Left; rows: { from: number; to: number } }

async function day(backlog: boolean, count: number, rows: number, each: number, page?: Page) {
  const d = await daemon('empty', { apart: true, marks: true, edit: registered })
  const b = new Second(d, SECOND)
  marked(b.data)
  const settings = readFileSync(join(b.data, 'workriver.json'))
  const link = new Link(b)
  try {
    await b.connect()
    const [there, home] = await teams(d, [SECOND, await local(d)])
    // The kept commands go to the second machine's own port, as its agents send them.
    process.env.SAMPLE_PORT = new URL(JSON.parse(readFileSync(join(b.data, 'agents', there!.id, 'launch.json'), 'utf8')).daemon).port
    const load = await workload({ d, dir: d.data } as unknown as Service, there!, count, backlog ? each : 0, false)
    link.cut()
    await b.is(false)
    await load.fill()
    await b.end()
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
      return { send, other, from, to: left() }
    }
    const before = left().commands
    assert.equal(before, backlog ? count * each : 0, 'the kept commands')
    // Two known holds, before anything is sent: each must be in its own number.
    const control = await pair(true)
    const began = Date.now()
    b.start()
    if (backlog) {
      await until(d.data, 'the backlog is on its way', m => m[1] === 'copy' && m[2]! in heads && Number(m[3]) > heads[m[2]!]! - rows)
      await expect.poll(() => left().commands, { intervals: [50] }).toBeLessThan(before)
    } else await b.is(true)
    const taken: Awaited<ReturnType<typeof pair>>[] = []
    for (let i = 0; i < 3 + (smoke ? 3 : 50); i++) taken.push(await pair())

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
  } finally {
    await b.end()
    await link.end()
    await d.stop()
  }
}

const HELD = 700
const wait = (ms: number) => new Promise<void>(ok => setTimeout(ok, ms))
const place = (l: Lead) => `intent:${l.intent}`
const conversation = (d: Daemon, l: Lead) => d.api.get<ChatPage>(`/api/chat?place=${place(l)}&limit=20`)

async function quiet(d: Daemon, l: Lead) {
  await expect.poll(async () => (await d.api.get(`/api/agents/${l.id}`)).agent.state, { timeout: 0, intervals: [20] }).toBe('idle')
}

/** Nothing can be written while this holds the main file's one write turn. */
async function blocked(d: Daemon) {
  const db = new DatabaseSync(join(d.data, 'workriver.sqlite'))
  db.exec('PRAGMA busy_timeout=5000; BEGIN IMMEDIATE')
  void wait(HELD).then(() => { db.exec('ROLLBACK'); db.close() })
}

/** Item 8: from sending to "in progress", drawn or read. The turn is held meanwhile, then stopped. */
async function sendOne(d: Daemon, l: Lead, page?: Page, hold = false): Promise<number> {
  const before = (await d.api.get(`/api/agents/${l.id}`)).agent.turn
  if (hold) await blocked(d)
  let ms: number
  if (page) {
    const mine = await own(page, Infinity, true)
    ms = mine.progress!
  } else {
    const text = 'mine' + randomUUID().replaceAll('-', '') + ' hold', from = Date.now()
    const sent = d.api.post('/api/chat/post', { place: place(l), text, to: 'agent:' + l.id, draft: randomUUID() })
    for (;;) {
      const word = (await conversation(d, l)).messages.find(m => m.text === text)?.delivery?.word
      ms = Date.now() - from
      if (word === 'in_progress') break
      assert(!word || !['took_effect', 'did_not_take_effect'].includes(word), 'in progress not observed')
    }
    expect((await sent).status).toBe(200)
  }
  // The mark can be read before the turn it opens is on record: stop that turn, not the one before.
  let agent: { state: string; generation: number; turn: number }
  do agent = (await d.api.get(`/api/agents/${l.id}`)).agent
  while (agent.state !== 'working' || agent.turn === before)
  const { generation, turn } = agent
  expect((await d.api.post(`/api/agents/${l.id}/stop`, { generation, turn })).status).toBe(200)
  return ms
}

/** Item 10: from the commit of a message of another session to the page, or a read, that has it. */
async function otherOne(d: Daemon, l: Lead, page?: Page, hold = false): Promise<number> {
  const text = 'other' + randomUUID().replaceAll('-', '')
  let release!: () => void
  const released = new Promise<void>(ok => (release = ok))
  if (page && hold) await page.route('**/api/chat?**', async r => { await released; await r.continue() })
  const seen = page ? shown(page, '[data-conversation-list] [data-message]', 'message', text) : (async () => {
    for (;;) {
      if (hold) await released
      const m = (await conversation(d, l)).messages.find(m => m.text === text)
      if (m) return { at: Date.now(), id: m.id }
    }
  })()
  const sent = await d.api.post('/api/chat/post', { place: place(l), text, draft: randomUUID() })
  expect(sent.status).toBe(200)
  if (hold) { await wait(HELD); release() }
  const { at, id } = await seen
  if (page && hold) await page.unrouteAll({ behavior: 'wait' })
  assert.equal(id, sent.body.message.id, 'another message was read')
  const written = marks(d.data).filter(m => m[1] === 'message' && m[2] === id)
  assert.equal(written.length, 1, 'one commit of the message')
  return at - Number(written[0]![0])
}

for (const backlog of [false, true]) {
  const name = backlog ? 'the always-on machine while the second sends a day' : 'the always-on machine with nothing kept'
  const n = { count: Number(process.env.AGENTS), rows: Number(process.env.ROWS), each: Number(process.env.COMMANDS) }
  test(`${name}, on screen`, async ({ page }) => {
    test.skip(kind !== 'page')
    test.setTimeout(smoke ? 90_000 : 0)
    await day(backlog, n.count, n.rows, n.each, page)
  })
  test(`${name}, read`, async () => {
    test.skip(kind !== 'service')
    test.setTimeout(smoke ? 90_000 : 0)
    await day(backlog, n.count, n.rows, n.each)
  })
}
