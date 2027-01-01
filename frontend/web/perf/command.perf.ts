// The service gates are owned by this process test. One seed per condition.
import { expect, test } from '@playwright/test'
import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir, cpus, arch, platform, release, totalmem, loadavg } from 'node:os'
import { join } from 'node:path'
import { BINARY } from '../e2e/daemon'
import { writeSettings, leads, sender, start, outcomes, type Entry } from './approvalLoad'
import { writeFile } from 'node:fs/promises'
import { DatabaseSync } from 'node:sqlite'
import assert from 'node:assert/strict'
import { untilEvent } from './copyTrace'
import { OUT } from './measure'

type Call = { seq: number; begin: number; end: number; queued: boolean }
function stages(c: Call, received: number, kept: number, committed: number, stored: number) {
  const answer = c.queued ? kept : stored
  assert(c.begin <= received && received <= kept && kept <= committed && committed <= stored &&
    answer <= c.end && (!c.queued || c.end <= committed), 'wrong commit order or clock')
  return { roundTrip: c.end - c.begin, local: kept - received, main: committed - kept, store: stored - committed,
    receipt: c.end - answer, caller: c.end - received, final: stored - received }
}

test('a queued receipt ends before replay, never subtract it from a later result', () => {
  expect(stages({ seq: 2, begin: 10, end: 40, queued: true }, 15, 30, 70, 90)).toEqual({
    roundTrip: 30, local: 15, main: 40, store: 20, receipt: 10, caller: 25, final: 75,
  })
})
test('a direct reply follows both commits and the stored outcome', () => {
  expect(stages({ seq: 1, begin: 10, end: 94, queued: false }, 15, 30, 70, 90)).toEqual({
    roundTrip: 84, local: 15, main: 40, store: 20, receipt: 4, caller: 79, final: 75,
  })
})
test('a tap before the main commit is invalid', () => {
  expect(() => stages({ seq: 1, begin: 10, end: 94, queued: false }, 15, 30, 95, 90)).toThrow('order')
})

// NOOP observes SQLite's backfill counter without requesting a checkpoint.
// Count advances, including across WAL restarts, outside the timed call.
type Wal = { log: number; checkpointed: number }
function wal(db: DatabaseSync): Wal {
  const row = db.prepare('PRAGMA wal_checkpoint(NOOP)').get()!
  assert(row.busy === 0 && Number(row.log) >= 0 && Number(row.checkpointed) >= 0)
  return { log: Number(row.log), checkpointed: Number(row.checkpointed) }
}
function advances(rows: Wal[]) {
  let n = 0
  for (let i = 1; i < rows.length; i++) {
    const prev = rows[i - 1]
    const next = rows[i]
    // SQLite can reuse the WAL only after a complete backfill. If the
    // preceding snapshot already saw it complete, don't count it twice.
    const restarted = next.log < prev.log || next.checkpointed < prev.checkpointed
    if (restarted && prev.checkpointed < prev.log) n++
    if (next.checkpointed > (restarted ? 0 : prev.checkpointed)) n++
  }
  return n
}

const clock = () => Number(process.hrtime.bigint() / 1000n)

test('receipt after both stores and the main commit on a common clock', async () => {
  const mode = process.env.SAMPLE_WRITES
  test.skip(!mode)
  test.setTimeout(0)
  expect(['empty', 'ahead', 'offline', 'control']).toContain(mode)
  const attach = process.env.ATTACH === '1'
  const n = Number(process.env.SAMPLES ?? 201)
  assert(Number.isSafeInteger(n) && n > 0)
  const root = mkdtempSync(join(tmpdir(), 'wr-'))
  const data = join(root, 'data')
  const dir = join(data, 'measure')
  const log = join(dir, 'events')
  mkdirSync(join(root, 'home'))
  const base = process.env.SAMPLE_DIR ?? OUT
  mkdirSync(base, { recursive: true })
  const out = mkdtempSync(join(base, 'writes-' + mode + (attach ? '-file-' : '-text-')))
  const machineInfo = { platform: platform(), release: release(), arch: arch(), cores: cpus().length,
    model: cpus()[0].model, bytes: totalmem(), load: loadavg()[0], sqlite: process.versions.sqlite }
  console.log(out)
  execFileSync(BINARY, ['seed', '--data', data, '--profile', 'small', '--seed', '1'])
  mkdirSync(dir)
  writeFileSync(log, '')
  writeFileSync(join(dir, mode === 'control' ? 'control' : 'timing'), '')
  const ahead = mode === 'ahead'
  const offline = mode === 'offline'
  const queued = ahead || offline
  for (const name of ahead ? ['ahead'] : offline ? ['cut', 'restore'] : []) execFileSync('mkfifo', [join(dir, name)])
  const until = (stage: string, seq?: number) => untilEvent(log, ([, k, id]) => k === stage && (seq === undefined || id === String(seq)))
  const t = await start(data)
  const machine = new DatabaseSync(join(data, 'agents', 'machine.sqlite'), { readOnly: true })
  const main = new DatabaseSync(join(data, 'workriver.sqlite'), { readOnly: true })
  try {
    const settings = writeSettings(dir)
    writeFileSync(join(out, 'run.json'), JSON.stringify({ machineInfo, mode, attach, n, settings }))
    const [a] = await leads(t)
    const post = sender(t, a.id)
    const entries: Entry[] = []
    const calls: Call[] = []
    // Force the read-only connections to enter WAL mode before sampling.
    for (const db of [machine, main]) assert.equal(db.prepare('PRAGMA journal_mode').get()!.journal_mode, 'wal')
    const snapshot = () => ({ main: wal(main), machine: wal(machine) })
    const checkpoints = [snapshot()]
    async function send(head: boolean) {
      const seq = entries.length + 1
      const body = { text: 'sample command ' + seq, place: 'intent:' + a.intent }
      entries.push({ seq, body, path: 'chat/post', agent: a.id })
      const form = new FormData()
      if (attach && !head) {
        const bytes = new Uint8Array(65536)
        new DataView(bytes.buffer).setUint32(0, seq)
        form.append('post', JSON.stringify(body))
        form.append('file', new Blob([bytes]), 'sample.bin')
      }
      const begin = clock()
      const r = await post('chat/post', attach && !head ? form : body)
      const end = clock()
      if (queued && !head) assert.deepEqual(r, { kept: seq })
      else assert(r.seq === seq && r.recorded)
      if (!head) calls.push({ seq, begin, end, queued })
    }
    if (offline) {
      await until('walked')
      await writeFile(join(dir, 'cut'), 'go')
      await until('left')
    }
    for (let i = 0; i <= n; ++i) {
      const first = ahead ? send(true) : undefined
      if (first) await until('data-ready', entries.length)
      await send(false)
      if (first) {
        await writeFile(join(dir, 'ahead'), 'go')
        await first
        await until('saved', entries.length)
      }
      checkpoints.push(snapshot())
    }
    if (offline) {
      await writeFile(join(dir, 'restore'), 'go')
      await untilEvent(log, ([, k, id]) => {
        if (k === 'saved') checkpoints.push(snapshot())
        return k === 'saved' && Number(id) === entries.length
      })
    } else if (mode !== 'control') await until('saved', entries.length)
    const { commands, expected } = outcomes(data, entries)
    assert.deepEqual(commands, expected)
    const files = main.prepare(`SELECT count(*) AS n FROM attachment a JOIN message m ON m.id=a.message_id
      WHERE m.text LIKE 'sample command %' AND a.size=65536 AND a.name='sample.bin'`).get()!
    assert.equal(files.n, attach ? n + 1 : 0)
    const events = readFileSync(log, 'utf8').trim().split('\n').map(s => s.split(' '))
    const marks = (k: string) => events.filter(e => e[1] === k)
    const times = (k: string) => marks(k).map(e => Number(e[0]))
    const [received, kept, committed, stored] = ['body-received', 'kept', 'data-committed', 'stored-answer'].map(times)
    if (mode !== 'control') {
      for (const list of [received, kept, committed, stored]) assert.equal(list.length, entries.length)
      for (const k of ['command', 'data-committed', 'saved']) assert.deepEqual(marks(k).map(e => Number(e[2])), entries.map(e => e.seq))
      assert.equal(marks('unsaved').length, 0)
      assert.equal(marks('left').length, offline ? 1 : 0)
      if (offline) assert(times('left')[0] < received[0] && kept.at(-1)! <= times('connected')[1])
    } else assert.equal(received.length, 0)
    const samples = calls.map(c => {
      const i = c.seq - 1
      return mode === 'control' ? { roundTrip: c.end - c.begin } : stages(c, received[i], kept[i], committed[i], stored[i])
    })
    // Exclude the first admission and its replay (the warm-up).
    const windows = offline ? [checkpoints.slice(1, n + 2), checkpoints.slice(n + 2)] : [checkpoints.slice(1)]
    const count = (key: 'main' | 'machine') => windows.reduce((v, w) => v + advances(w.map(x => x[key])), 0)
    const counts = { main: count('main'), machine: count('machine') }
    const summary = Object.fromEntries(Object.keys(samples[0]).map(key => {
      const sorted = samples.slice(1).map(s => Number(s[key as keyof typeof s])).sort((a, b) => a - b)
      return [key, [0.5, 0.95, 1].map(q => sorted[Math.ceil(q * n) - 1] / 1000)]
    }))
    writeFileSync(join(out, 'raw.json'), JSON.stringify({ machineInfo, settings, calls, samples, checkpoints, commands }))
    const result = { mode, attach, n, settings, counts, summary }
    writeFileSync(join(out, 'checked.json'), JSON.stringify(result))
    console.log(JSON.stringify(result))
  } finally {
    machine.close()
    main.close()
    await t.stop()
    writeFileSync(join(out, 'events'), readFileSync(log))
    rmSync(root, { recursive: true })
  }
})

test('a WAL restart between snapshots counts an unseen checkpoint only once', () => {
  const series = [[997, 0], [4, 0], [1001, 1001], [7, 0], [11, 4], [12, 4], [17, 17]]
  expect(advances(series.map(([log, checkpointed]) => ({ log, checkpointed })))).toBe(4)
})
