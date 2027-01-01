// Preparation uses the existing agent routes on the data service. Measured
// writes always go to the process test's machine port, even while disconnected.
import assert from 'node:assert/strict'
import { DatabaseSync } from 'node:sqlite'
import { join } from 'node:path'
import { expect } from '@playwright/test'
import { execFileSync, spawnSync } from 'node:child_process'
import { writeFile } from 'node:fs/promises'
import { untilEvent } from './copyTrace'
import { mkdirSync, rmSync, symlinkSync, writeFileSync, readFileSync } from 'node:fs'
import { freePort } from '../e2e/daemon'
import { target } from './measure'

export type Service = Awaited<ReturnType<typeof target>>
export type Lead = { id: string; project: string; intent: string }

export function writeSettings(dir: string) {
  const read = (name: string) => JSON.parse(readFileSync(join(dir, name + '.sqlite.json'), 'utf8'))
  return { main: read('workriver'), output: read('output'), machine: read('machine') }
}

export function one(path: string, sql: string, ...args: string[]) {
  const db = new DatabaseSync(path, { readOnly: true })
  try { return db.prepare(sql).get(...args)! } finally { db.close() }
}

export function sender(t: Service, id: string, prepare = false) {
  const { secret } = one(join(t.dir, 'workriver.sqlite'),
    "SELECT secret FROM token WHERE agent_id=? AND kind='agent' AND ended_at IS NULL", id)
  const origin = prepare ? t.d.origin : 'http://127.0.0.1:' + process.env.SAMPLE_PORT
  return async (path: string, body: unknown) => {
    const payload = body instanceof FormData ? { body } : { body: JSON.stringify(body) }
    const r = await fetch(origin + '/api/' + path, {
      method: 'POST', headers: { authorization: 'Bearer ' + secret, ...(body instanceof FormData ? {} : { 'content-type': 'application/json' }) },
      ...payload,
    })
    if (r.status !== 200) throw Error(path + ' HTTP ' + r.status + ' ' + await r.text())
    return r.json() as Promise<any>
  }
}

export type Entry = { agent: string; path: string; body: { text?: string; place?: string }; seq: number }

// Start one task for each writer. An attempt to start it again must fail
// for that particular reason. Keep these tasks out of the approval channel.
// `attach`: each command carries a file of 31 MiB; only the caller says so.
export async function workload(t: Service, lead: Lead, count: number, each: number, outputOnly: boolean, attach = false) {
  const post = sender(t, lead.id, true)
  const writers: { id: string; path: string; post: ReturnType<typeof sender> }[] = []
  const line = (await t.d.api.get('/api/intents/' + lead.intent)).lines[0].id
  for (let i = 0; i < count; ++i) {
    const { task } = await post('intents/' + lead.intent + '/tasks', { kind: 'implement', line, title: 'Sample ' + i, text: 'Measure commands' })
    const path = 'tasks/' + task.id
    let id = lead.id
    if (i) {
      id = (await post('intents/' + lead.intent + '/agents', { name: 'sample-' + i, harness: 'claude' })).agent.id
      for (;;) {
        const a = (await t.d.api.get('/api/agents?project=' + lead.project + '&state=live')).items.find((a: Lead) => a.id === id)
        if (a?.situation.row === 'idle') break
        if (a?.unusable_reason || ['lost', 'stopped'].includes(a?.situation.row)) throw Error('writer unavailable ' + id)
      }
      await post(path + '/assign', { agent: id })
    }
    const started = await sender(t, id, true)(path + '/start', {})
    assert.equal(started.task.state, 'doing')
    writers.push({ id, path, post: sender(t, id) })
  }
  const entries: Entry[] = []
  return {
    entries,
    workers: writers.slice(1).map(w => w.id),
    async fill() {
      if (outputOnly) return
      for (let i = 0; i < each; ++i) {
        for (const w of writers) {
          const seq = entries.length + 1
          const text = 'sample command ' + seq
          const path = i % 10 === 9 ? w.path + '/start' : i % 10 === 8 ? w.path + '/notes' : 'chat/post'
          const body = i % 10 === 9 ? {} : i % 10 === 8 ? { text } : { place: 'intent:' + lead.intent, text }
          let form
          if (attach) {
            form = new FormData()
            form.append('post', JSON.stringify(body))
            form.append('file', new Blob([Buffer.alloc(31 * 1024 * 1024, 0xa5)]), 'large.bin')
          }
          assert.deepEqual(await w.post(path, form ?? body), { kept: seq })
          entries.push({ agent: w.id, path, body, seq })
        }
      }
    },
  }
}

// Supply as fast as the machine admits, with no artificial interval or
// product priority. A direct answer identifies a gap in the queue.
export async function feed(t: Service, lead: Lead, entries: Entry[], count: number) {
  const post = sender(t, lead.id)
  const start = Date.now()
  const gaps: number[] = []
  for (let i = 0; i < count; i++) {
    const seq = entries.length + 1
    const body = { place: 'intent:' + lead.intent, text: 'sample command ' + seq }
    const answer = await post('chat/post', body)
    if (answer.kept === undefined) {
      assert(answer.recorded && answer.seq === seq)
      gaps.push(seq)
    } else assert.equal(answer.kept, seq)
    entries.push({ agent: lead.id, path: 'chat/post', body, seq })
  }
  return { start, end: Date.now(), count, gaps }
}

// Compare against the independent business rows, including the delivery
// for each kept refusal. Read each table once even for a day of commands.
export function outcomes(data: string, entries: Entry[], machineAt = data) {
  const machine = new DatabaseSync(join(machineAt, 'agents', 'machine.sqlite'), { readOnly: true })
  const db = new DatabaseSync(join(data, 'workriver.sqlite'), { readOnly: true })
  try {
    const rows = machine.prepare('SELECT seq,agent_id,path,outcome FROM command ORDER BY seq').all()
    assert.equal(rows.length, entries.length)
    const commands = rows.map(({ seq, agent_id, path, outcome }, i) => {
      assert.equal(seq, entries[i].seq)
      assert.equal(agent_id, entries[i].agent)
      assert.equal(path, '/api/' + entries[i].path)
      return JSON.parse(String(outcome))
    })
    const made = db.prepare(`SELECT m.id,m.author AS agent,m.text,d.thing_id AS delivery FROM message m
      LEFT JOIN delivery d ON d.thing_id=m.id WHERE m.text LIKE 'sample command %' OR m.text LIKE 'Command % was refused. See workriver kept %'
      UNION ALL SELECT id,agent_id,text,NULL FROM note WHERE text LIKE 'sample command %'`).all()
    const byText = new Map(made.map(x => [x.text, x]))
    assert.equal(byText.size, entries.length)
    assert.equal(made.length, entries.length)
    const notices: string[] = []
    const expected = entries.map(({ seq, agent, body }, i) => {
      if (!body.text) {
        const { refused } = commands[i]
        assert.match(refused, /Doing, not a task to start/)
        const notice = byText.get('Command ' + seq + ' was refused. See workriver kept ' + seq + '.')
        assert(notice?.delivery && notice.agent === 'system')
        notices.push(String(notice.id))
        return { seq, refused }
      }
      const x = byText.get(body.text)!
      assert.equal(x.agent, agent)
      assert.equal(x.delivery, null)
      return { seq, recorded: String(x.id) }
    })
    return { commands, expected, notices }
  } finally {
    db.close()
    machine.close()
  }
}

export async function start(data: string) {
  const port = await freePort()
  expect(port).not.toBe(47820)
  if (process.platform === 'darwin') expect(spawnSync('lsof', ['-nP', '-iTCP:' + port]).status).toBe(1)
  process.env.SAMPLE_PORT = String(port)
  const t = await target(data)
  const until = (done: (e: string[]) => boolean) => untilEvent(join(data, 'measure/events'), done, t.exited)
  return { ...t, until }
}

export async function leads(t: Service, ids: string[] = []) {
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

export async function prepare(data: string, out: string, count: number, each: number, outputOnly: boolean) {
  const dir = join(data, 'measure')
  const log = join(dir, 'events')
  const fifo = (name: string) => execFileSync('mkfifo', [join(dir, name)])
  mkdirSync(dir)
  // Keep appends outside the run unit’s private tmp even if the worker dies.
  writeFileSync(join(out, 'events'), '')
  symlinkSync(join(out, 'events'), log)
  fifo('cut')
  const setup = await start(data)
  let prepared
  try {
    expect(readFileSync(log, 'utf8')).toContain(' bound ')
    prepared = await Promise.race([(async () => {
      const [a, writer] = await leads(setup)
      const load = await workload(setup, writer, count, each, outputOnly, process.env.RESEND === 'attachment')
      await setup.until(([, k]) => k === 'walked')
      await writeFile(join(dir, 'cut'), 'go')
      await setup.until(([, k]) => k === 'left')
      await load.fill()
      return { a, writer, load }
    })(), setup.exited!])
  } finally {
    await setup.stop()
  }
  rmSync(join(dir, 'cut'))
  writeFileSync(join(out, 'setup'), readFileSync(log))
  return { dir, log, ...prepared, fifo }
}
