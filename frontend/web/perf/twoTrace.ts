// One operation through two machines, by one number: the word the user sends, which the agent
// says back. The marks of each machine service are read from that service's own directory, and
// the directory is tied to the machine by the command table the data service recorded when it
// bound it. So a run counts for a machine only when that machine's own files show the work.
import assert from 'node:assert/strict'
import { existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

/** `<ms since 1970> <kind> ...`, a line a service appended (dev/measure.rs). */
export type Mark = string[]
export type Row = { file: string; generation: number; seq: number; text: string }

/** What a machine service's own directory shows. */
export interface Service {
  machine: string
  /** Its command table's identity. */
  table: string
  marks: Mark[]
  /** The start of the agent it holds, or none: the agent never ran there. */
  launched: number | null
  /** The row in which the agent said the word, in the agent's own file. */
  said: Row | null
  /** Each agent's last row in its own file, for those asked for. */
  last: Record<string, number>
  /** The agent's last row that is sent, whole. */
  end: string | null
}

export interface Evidence {
  word: string
  agent: string
  /** The machine that is said to have done the work. */
  claimed: string
  /** What the data service recorded: the agent's machine, each machine's command table. */
  recorded: { machine: string; generation: number; tables: Record<string, string | null> }
  /** `answered`: the message the service named in its answer to this very request. */
  page: { enter: number; own: number; answered: string; message: string; drawn: number; row: number }
  /** `end`: the last row of the agent's that is there, whatever the marks say. */
  data: { marks: Mark[]; copy: Row | null; end: string | null }
  services: Service[]
  /** Asked for when a backlog is the condition: the machine that sends it, and each history's rows. */
  backlog?: { machine: string; rows: Record<string, number> }
}

function read<T>(file: string, f: (db: DatabaseSync) => T): T {
  const db = new DatabaseSync(file, { readOnly: true })
  try { return f(db) } finally { db.close() }
}

export const marks = (data: string): Mark[] =>
  readFileSync(join(data, 'measure', 'events'), 'utf8').split('\n').filter(Boolean).map(l => l.split(' '))

/** An agent's rows as a file holds them. A harness's own frames are read on request, never sent. */
const held = (file: string, from: string, order: string, ...a: string[]) => existsSync(file)
  ? read(file, db => db.prepare(`SELECT generation, seq, kind, body FROM ${from} ORDER BY ${order}`).all(...a).map(r => Object.values(r).join(' '))) : []
const sent = (data: string, agent: string, order = 'seq') => held(join(data, 'agents', agent, 'output.sqlite'), "event WHERE kind <> 'frame'", order)
const copied = (data: string, agent: string, order = 'seq') => held(join(data, 'output.sqlite'), 'output WHERE agent_id = ?', order, agent)
const LAST = 'seq DESC LIMIT 1'

/** Read from one machine service's directory alone; nothing here comes from the data service. */
export function service(data: string, agent: string, word: string, others: string[] = []): Service {
  const own = join(data, 'agents', agent)
  const file = join(own, 'output.sqlite')
  const said = existsSync(file) ? read(file, db => {
    const r = db.prepare(`SELECT value AS file, generation, seq, json_extract(body, '$.text') AS text FROM meta, event
      WHERE key = 'file' AND kind = 'message' AND json_extract(body, '$.text') = ?`).all(word)
    assert(r.length < 2, 'the word was said twice')
    return r.length ? { ...r[0] } as unknown as Row : null
  }) : null
  return {
    machine: JSON.parse(readFileSync(join(data, 'workriver.json'), 'utf8')).machine_id,
    table: read(join(data, 'agents', 'machine.sqlite'), db => String(db.prepare('SELECT id FROM identity').get()!.id)),
    marks: marks(data),
    launched: existsSync(join(own, 'launch.json')) ? JSON.parse(readFileSync(join(own, 'launch.json'), 'utf8')).generation : null,
    said,
    end: sent(data, agent, LAST)[0] ?? null,
    last: Object.fromEntries([agent, ...others].flatMap(id => {
      const f = join(data, 'agents', id, 'output.sqlite')
      return existsSync(f) ? [[id, read(f, db => Number(db.prepare('SELECT max(seq) AS n FROM event').get()!.n))]] : []
    })),
  }
}

/** Read from the data service's directory alone. */
export function recorded(data: string, agent: string, word: string): Pick<Evidence, 'recorded' | 'data'> {
  const main = read(join(data, 'workriver.sqlite'), db => ({
    ...(db.prepare('SELECT machine_id AS machine, generation FROM agent WHERE id = ?').get(agent) as { machine: string; generation: number }),
    tables: Object.fromEntries(db.prepare('SELECT id, command_table FROM machine').all().map(m => [String(m.id), m.command_table as string | null])),
  }))
  const copy = read(join(data, 'output.sqlite'), db => db.prepare(`SELECT file, generation, seq, json_extract(body, '$.text') AS text
    FROM output WHERE agent_id = ? AND kind = 'message' AND json_extract(body, '$.text') = ?`).get(agent, word))
  return { recorded: main, data: { marks: marks(data), copy: copy ? { ...copy } as unknown as Row : null, end: copied(data, agent, LAST)[0] ?? null } }
}

/** Every row of `agent`'s own file on its machine that is sent, and every row of it the data service holds. */
export const rows = (machine: string, data: string, agent: string) => ({ own: sent(machine, agent), copied: copied(data, agent) })

const at = (m: Mark) => Number(m[0])
/** How far `agent`'s output was stored by `time`. */
const through = (data: Mark[], agent: string, time = Infinity) =>
  data.reduce((n, m) => (m[1] === 'copy' && m[2] === agent && at(m) <= time ? Math.max(n, Number(m[3])) : n), 0)

/** Rows of the backlog not stored yet at `time`: what its machine still had to send. */
export function behind(e: Evidence, time: number): number {
  const from = e.services.find(s => s.machine === e.backlog!.machine)!
  return Object.entries(e.backlog!.rows).reduce((n, [id, rows]) =>
    n + Math.min(rows, Math.max(0, from.last[id]! - through(e.data.marks, id, time))), 0)
}

export const STRETCHES = ['written', 'said', 'stored', 'drawn'] as const
export type Stretch = (typeof STRETCHES)[number]

/**
 * The four stretches of one operation, or a throw that says why the run counts for nothing.
 * Every check compares what two sides hold; a claim is never taken as its own proof.
 */
export function check(e: Evidence): { times: number[]; ms: Record<Stretch, number>; total: number; own: number; behind?: { sent: number; drawn: number } } {
  // Which machine. Its directory, its table, the data service's record, the agent's own start.
  for (const s of e.services) assert(s.table && e.recorded.tables[s.machine] === s.table, `another machine: the directory of ${s.machine} has another command table`)
  assert.equal(new Set(e.services.map(s => s.table)).size, e.services.length, 'another machine: one directory read twice')
  assert.equal(e.recorded.machine, e.claimed, 'another machine: the agent is not recorded there')
  const [did, ...more] = e.services.filter(s => s.said)
  assert(did && !more.length && did.machine === e.claimed, 'another machine: the work was not done there')
  assert.equal(did.launched, e.recorded.generation, 'another machine: the agent did not start there')
  for (const s of e.services) assert(s === did || s.launched === null, 'another machine: the agent started on both')
  const sources = e.services.flatMap(s => s.marks.filter(m => m[1] === 'source' && m[4] === e.word).map(m => ({ s, m })))
  assert(sources.length === 1 && sources[0]!.s === did, 'another machine: the word was not marked there')

  // One number at both ends: the word, its message, the row that says it, the row drawn.
  const said = did.said!, source = sources[0]!.m
  assert(source[2] === e.agent && Number(source[3]) === said.seq, 'wrong pairing: another row was marked')
  const written = e.data.marks.filter(m => m[1] === 'message' && m[2] === e.page.message)
  assert.equal(written.length, 1, 'wrong pairing: the message drawn was not written once')
  assert.equal(e.page.message, e.page.answered, 'wrong pairing: the message drawn is not the one of this request')
  assert(e.data.copy, 'missing row: the answer is not stored')
  assert.deepEqual(e.data.copy, said, 'wrong pairing: another row was stored')
  assert.equal(e.page.row, said.seq, 'wrong pairing: another row was drawn')
  const stored = e.data.marks.find(m => m[1] === 'copy' && m[2] === e.agent && Number(m[3]) >= said.seq)
  assert(stored, 'missing row: the answer has no commit')
  assert(through(e.data.marks, e.agent) >= did.last[e.agent]!, 'missing row: the last row is not stored')
  assert(did.end && e.data.end === did.end, 'missing row: the last row is not there, whatever its commit says')

  const times = [e.page.enter, at(written[0]!), at(source), at(stored), e.page.drawn]
  assert(times.every((t, i) => Number.isFinite(t) && (!i || t >= times[i - 1]!)), `wrong pairing: the times do not follow: ${times}`)
  assert(e.page.own >= e.page.enter && e.page.own <= e.page.drawn, 'wrong pairing: the message was not drawn between')

  let left
  if (e.backlog) {
    assert(e.backlog.machine !== e.claimed, 'no backlog of another machine')
    assert(e.services.some(s => s.machine === e.backlog!.machine) && Object.keys(e.backlog.rows).length, 'no backlog')
    left = { sent: behind(e, e.page.enter), drawn: behind(e, e.page.drawn) }
    assert(left.sent > 0 && left.drawn > 0, `no backlog left: ${left.sent} rows at the start, ${left.drawn} at the end`)
  }
  const ms = Object.fromEntries(STRETCHES.map((k, i) => [k, times[i + 1]! - times[i]!])) as Record<Stretch, number>
  return { times, ms, total: times[4]! - times[0]!, own: e.page.own - e.page.enter, ...(left ? { behind: left } : {}) }
}

/** The one stretch that holds the whole of [from, to]; none when it crosses from one to another. */
export function holding(times: number[], from: number, to: number): Stretch | null {
  const i = STRETCHES.findIndex((_, i) => times[i]! <= from && to <= times[i + 1]!)
  return i < 0 ? null : STRETCHES[i]!
}
