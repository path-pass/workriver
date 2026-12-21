// Synthetic offline writes and histories. Only the two service processes count towards RSS.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { arch, cpus, platform, release, tmpdir, totalmem } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { test } from '@playwright/test'
import { BINARY } from '../e2e/daemon'
import { one, outcomes, prepare, start, writeSettings, type Entry } from './approvalLoad'

function read<T>(file: string, inspect: (db: DatabaseSync) => T) {
  const db = new DatabaseSync(file, { readOnly: true })
  try { return inspect(db) } finally { db.close() }
}

function disk(data: string) {
  const size = (path: string) => existsSync(path) ? statSync(path).size : 0
  const attachments = join(data, 'attachments')
  const files = ['workriver', 'agents/machine', 'output'].map(name => {
    const path = join(data, name + '.sqlite')
    return { name, bytes: size(path), wal: size(path + '-wal'),
      sizes: read(path, db => db.prepare('SELECT name, pgsize FROM dbstat WHERE aggregate=TRUE ORDER BY name').all()) }
  })
  return { files, attachments: readdirSync(attachments).reduce((n, f) => n + size(join(attachments, f)), 0) }
}

function memory(pids: number[]) {
  return pids.map(pid => {
    if (platform() === 'linux') {
      const status = readFileSync('/proc/' + pid + '/status', 'utf8')
      return { rss: Number(/VmRSS:\s+(\d+)/.exec(status)![1]), peak: Number(/VmHWM:\s+(\d+)/.exec(status)![1]) }
    }
    const rss = Number(execFileSync('ps', ['-p', String(pid), '-o', 'rss=']))
    assert(rss > 0)
    return { rss, peak: rss }
  })
}

function requests(file: string, entries: Entry[]) {
  return read(file, db => {
    const rows = db.prepare('SELECT * FROM command ORDER BY seq').all()
    assert.equal(rows.length, entries.length)
    const marks = new Set()
    return rows.map(({ seq, agent_id, method, path, body, size, outcome, mark, generation, content_type }, i) => {
      const e = entries[i], bytes = Buffer.from(JSON.stringify(e.body))
      assert(mark && !marks.has(mark) && Number(generation) > 0)
      marks.add(mark)
      if (process.env.RESEND === 'attachment') {
        assert.match(String(content_type), /^multipart\/form-data; boundary=/)
        assert.deepEqual([seq, agent_id, method, path, size, outcome], [1, e.agent, 'POST', '/api/chat/post', (body as Uint8Array).length, null])
        assert(Buffer.from(body as Uint8Array).includes(bytes))
        assert(Buffer.from(body as Uint8Array).includes(Buffer.alloc(31 * 1024 * 1024, 0xa5)))
        return { ...e, mark, generation, size }
      }
      assert.deepEqual([seq, agent_id, method, path, size, content_type, outcome],
        [e.seq, e.agent, 'POST', '/api/' + e.path, bytes.length, 'application/json', null])
      assert(bytes.equals(body as Uint8Array))
      return { ...e, mark, generation }
    })
  })
}

function verify(data: string, entries: Entry[], intent: string) {
  const checked = outcomes(data, entries)
  assert.deepEqual(checked.commands, checked.expected)
  const notices = read(join(data, 'workriver.sqlite'), db => {
    const notice = db.prepare(`SELECT m.id FROM message m JOIN delivery d ON d.thing_id=m.id
      JOIN task t ON t.thread_root=m.thread_root AND t.intent_id=m.intent_id WHERE t.id=? AND m.intent_id=?
      AND m.author='system' AND d.agent_id=? AND m.recipient='agent:'||d.agent_id AND m.text=?`)
    const note = db.prepare('SELECT id FROM note WHERE id=? AND task_id=? AND intent_id=?')
    const message = db.prepare('SELECT id FROM message WHERE id=? AND intent_id=? AND recipient IS NULL AND thread_root IS NULL')
    return entries.flatMap(({ agent, path, body, seq }, i) => {
      const task = path.split('/')[1], id = checked.expected[i].recorded
      if (!body.text) return [notice.get(task, intent, agent, 'Command ' + seq + ' was refused. See workriver kept ' + seq + '.')!.id]
      assert(body.place ? message.get(id!, intent) : note.get(id!, task, intent))
      return []
    })
  })
  assert.equal(one(join(data, 'agents/machine.sqlite'), 'SELECT count(*) n FROM command WHERE body IS NOT NULL').n, 0)
  return { ...checked, notices }
}

// Compare every copied body, including both pieces of the oversized row, in SQL.
function history(data: string, id: string, head: number, rows: number, target: boolean) {
  return read(join(data, 'output.sqlite'), db => {
    db.prepare('ATTACH ? AS src').run(join(data, 'agents', id, 'output.sqlite'))
    const totals = db.prepare(`SELECT count(*) n, sum(part>0) pieces, sum(octet_length(o.body)) bytes,
      sum(o.kind='delta') deltas, sum(o.seq=? AND o.body LIKE '%marked%') marked,
      sum(o.kind=e.kind AND o.turn=e.turn AND o.generation=e.generation AND o.at=e.at AND
        CASE WHEN o.seq=?-1 THEN o.part IN (1,2) AND o.body=substr(e.body,1+(o.part-1)*4194304,4194304)
             ELSE o.part=0 AND o.body=e.body END) matching
      FROM output o JOIN src.event e ON e.seq=o.seq WHERE agent_id=? AND file=(SELECT value FROM src.meta WHERE key='file')
      AND o.seq>? AND o.seq<=?`).get(head, head, id, head - rows, head)!
    assert.deepEqual({ ...totals }, { n: rows + 1, pieces: 2, bytes: (rows - 1) * 128 + 4194305,
      deltas: rows / 8, marked: Number(target), matching: rows + 1 })
    return totals
  })
}

test('every command, notice and history after reconnect', async () => {
  const { SAMPLE_DIR, RESEND: mode, PERF_BINARY } = process.env
  test.skip(!mode)
  test.setTimeout(0)
  const root = mkdtempSync(join(tmpdir(), 'ap-')), data = join(root, 'data')
  const out = mkdtempSync(join(SAMPLE_DIR!, 'round-'))
  const save = (name: string, x: unknown) => writeFileSync(join(out, name + '.json'), JSON.stringify(x))
  const count = Number(process.env.AGENTS), rows = Number(process.env.ROWS), each = Number(process.env.COMMANDS)
  const started = Date.now()
  try {
    mkdirSync(join(root, 'home'))
    execFileSync(BINARY, ['seed', '--data', data, '--profile', 'small', '--seed', '1'])
    const seed = Date.now()
    const { dir, log, writer, load, until } = await prepare(data, out, count, each, !each)
    const prepared = Date.now()
    const machine = join(data, 'agents/machine.sqlite')
    save('requests', requests(machine, load.entries))
    assert.equal(load.entries.length, count * each)
    const target = writer.id, ids = rows ? [target, ...load.workers] : []
    const paths = ids.map(id => join(data, 'agents', id, 'output.sqlite'))
    const heads = Object.fromEntries(ids.map((id, i) => [id, Number(one(paths[i], 'SELECT max(seq) n FROM event').n) + rows]))
    const generating = Date.now()
    if (rows) execFileSync(PERF_BINARY!, ['--append-day', String(rows), ...paths])
    const generated = Date.now()
    writeFileSync(log, '')
    writeFileSync(join(dir, 'resend'), '')
    const before = disk(data)
    const restart = Date.now()
    const t = await start(data)
    const bound = Date.now()
    try {
      const initial = memory(t.pids!), peak = initial.map(m => m.peak)
      const sample = () => memory(t.pids!).forEach((m, i) => { peak[i] = Math.max(peak[i], m.peak) })
      const interval = platform() === 'darwin' ? setInterval(sample, 250) : undefined
      const waiting = new Set(ids)
      let saved = 0, walked = false
      try {
        await until(([, k, id, n]) => {
          if (k === 'left') throw Error('unexpected disconnect')
          if (k === 'walked') walked = true
          if (k === 'saved') assert.equal(+id, ++saved)
          if (k === 'copy' && +n >= heads[id]) waiting.delete(id)
          return walked && !waiting.size && saved === load.entries.length
        })
        sample()
      } finally { clearInterval(interval) }
      const after = disk(data)
      const checks = verify(data, load.entries, writer.intent)
      if (mode === 'attachment') {
        const file = one(join(data, 'workriver.sqlite'), "SELECT sha256 FROM attachment WHERE message_id=? AND name='large.bin' AND size=32505856", checks.expected[0].recorded!)
        assert(readFileSync(join(data, 'attachments', String(file.sha256))).equals(Buffer.alloc(31 * 1024 * 1024, 0xa5)))
      }
      const histories = ids.map(id => history(data, id, heads[id], rows, id === target))
      save('raw', { mode, count, rows, each, target, heads, ...checks, histories, before, after, initial, peak,
        seedMs: seed - started, prepareMs: prepared - seed, generateMs: generated - generating, startupMs: bound - restart,
        restart, settings: writeSettings(dir), platform: platform(), release: release(), arch: arch(), cpus: cpus().length, memory: totalmem() })
    } finally { await t.stop() }
  } finally { rmSync(root, { recursive: true }) }
})
