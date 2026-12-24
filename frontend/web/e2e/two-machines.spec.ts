// Two machines accepted together: the data service, the always-on machine and a second one,
// each in its own directory on this computer.
import { execFileSync } from 'node:child_process'
import { rmSync } from 'node:fs'
import { writeFile } from 'node:fs/promises'
import { join } from 'node:path'
import { history } from '../perf/behind'
import { check, holding, rows, service, STRETCHES, type Evidence } from '../perf/twoTrace'
import { marked } from './daemon'
import { expect, test as base } from './fixtures'
import { local, operate, registered, SECOND, teams, until, views } from './pair'
import { Second } from './second'

const test = base.extend<{ mini: Second }>({
  seeded: { profile: 'empty', options: { apart: true, marks: true, edit: registered } },
  mini: async ({ keep, d }, use) => {
    await use(await keep(async () => {
      const m = new Second(d, SECOND)
      marked(m.data)
      return m
    }, m => m.end()))
  },
})

/** The evidence changed as a faulty measurement would leave it. */
const changed = (e: Evidence, change: (e: Evidence) => void) => {
  const copy = structuredClone(e)
  change(copy)
  return () => check(copy)
}

test('two_machine_trace: one number from the request to the page, on the machine that did the work', async ({ page, d, mini }) => {
  test.setTimeout(240_000)
  await mini.connect()
  const here = await local(d)
  const [there, home] = await teams(d, [SECOND, here])
  const view = await views(page, d, there!)
  // once: the evidence of one operation, which waited for its end.
  const first = (await operate(d, mini, there!, view)).evidence
  // once: the evidence of one operation, which waited for its end.
  const { evidence } = await operate(d, mini, there!, view)
  const good = check(evidence)
  expect(good.ms.written + good.ms.said + good.ms.stored + good.ms.drawn).toBe(good.total)

  // The two machines swapped: their directories, the claim, the data service's record.
  const swap = ([a, b]: Evidence['services'], ...keys: (keyof Evidence['services'][number])[]) => {
    for (const k of keys) [a, b].forEach((s, i) => Object.assign(s!, { [k]: evidence.services[1 - i]![k] }))
  }
  expect(changed(evidence, e => { e.services[0]!.machine = SECOND; e.services[1]!.machine = here })).toThrow('another machine: the directory')
  expect(changed(evidence, e => { e.claimed = here })).toThrow('another machine: the agent is not recorded there')
  expect(changed(evidence, e => { e.claimed = e.recorded.machine = here })).toThrow('another machine: the work was not done there')
  expect(changed(evidence, e => swap(e.services, 'said', 'last'))).toThrow('another machine: the work was not done there')
  expect(changed(evidence, e => swap(e.services, 'launched'))).toThrow('another machine: the agent did not start there')
  expect(changed(evidence, e => swap(e.services, 'marks'))).toThrow('another machine: the word was not marked there')
  expect(changed(evidence, e => { e.services[0] = e.services[1]! })).toThrow('another machine: one directory read twice')

  // The last row missing: on the data service, or only its commit.
  const last = evidence.services[1]!.last[there!.id]!
  expect(changed(evidence, e => { e.data.copy = null })).toThrow('missing row: the answer is not stored')
  expect(changed(evidence, e => { e.data.marks = e.data.marks.filter(m => !(m[1] === 'copy' && Number(m[3]) >= last)) })).toThrow('missing row')
  expect(changed(evidence, e => { e.services[1]!.last[there!.id] = last + 1 })).toThrow('missing row: the last row is not stored')

  // The last row alone is gone, all that was said of it stays: the one before it is the last now.
  expect(changed(evidence, e => { e.data.end = rows(mini.data, d.data, there!.id).copied.at(-2) as string })).toThrow('missing row: the last row is not there')

  // A wrong pairing: any one end taken from the operation before.
  expect(changed(evidence, e => { e.page.row = first.page.row })).toThrow('wrong pairing: another row was drawn')
  expect(changed(evidence, e => { e.page.message = first.page.message })).toThrow('wrong pairing: the message drawn is not the one of this request')
  expect(changed(evidence, e => { e.page.message = e.page.answered = first.page.message })).toThrow('wrong pairing: the times do not follow')
  // Another message, written once and within the very time of this one.
  expect(changed(evidence, e => {
    const m = e.data.marks.find(m => m[1] === 'message' && m[2] === e.page.message)!
    e.data.marks.push(m.with(2, e.page.message = 'another'))
  })).toThrow('wrong pairing: the message drawn is not the one of this request')
  expect(changed(evidence, e => { e.page.message = 'none' })).toThrow('wrong pairing: the message drawn was not written once')
  expect(changed(evidence, e => { e.data.copy = first.data.copy })).toThrow('wrong pairing: another row was stored')
  expect(changed(evidence, e => { e.services[1]!.said = first.services[1]!.said })).toThrow('wrong pairing: another row was marked')
  expect(changed(evidence, e => { e.page.drawn = first.page.drawn })).toThrow('wrong pairing: the times do not follow')

  // The same page and service with the work done here: valid for this machine alone, and what
  // one machine's measurement holds says nothing of the other.
  await view.output.close()
  // once: the evidence of one operation, which waited for its end.
  const alone = (await operate(d, mini, home!, await views(page, d, home!))).evidence
  check(alone)
  expect(changed(alone, e => { e.claimed = SECOND })).toThrow('another machine: the agent is not recorded there')
  expect(changed(alone, e => { e.claimed = e.recorded.machine = SECOND })).toThrow('another machine: the work was not done there')
  expect(changed(alone, e => { e.services.pop(); e.claimed = e.recorded.machine = SECOND })).toThrow('another machine: the work was not done there')
})

test('two_machine_trace: a delay held in one stretch is in that stretch and nowhere else', async ({ page, d, mini }) => {
  test.setTimeout(240_000)
  await mini.connect()
  const [there] = await teams(d, [SECOND])
  const view = await views(page, d, there!)
  for (const stretch of STRETCHES) {
    // once: the evidence of one operation, which waited for its end.
    const { evidence, held } = await operate(d, mini, there!, view, stretch)
    const { times, ms } = check(evidence)
    // By its two ends, not by its size: whatever else the computer does meanwhile.
    expect(holding(times, held!.from, held!.to), `${stretch}: held ${held!.from}-${held!.to} of ${times}`).toBe(stretch)
    expect(ms[stretch]).toBeGreaterThanOrEqual(held!.to - held!.from)
  }
})

test('two_machine_trace: with a backlog as the condition, one that is sent already counts for nothing', async ({ page, d, mini }) => {
  test.setTimeout(240_000)
  await mini.connect()
  const here = await local(d)
  const [there, home] = await teams(d, [SECOND, here])
  const rows = 2000
  await mini.cut()
  const heads = history(mini.data, there!.id, 1, rows, false, [])
  // The first page of the backlog stops at the rig: some is left for as long as it is held.
  const fifo = join(mini.data, 'measure', there!.id)
  execFileSync('mkfifo', [fifo])
  await mini.connect()
  await until(mini.data, 'the walk', m => m[1] === 'walked')
  const view = await views(page, d, home!)
  const backlog = { machine: SECOND, rows: { [there!.id]: rows } }
  const run = async (): Promise<Evidence> => {
    // once: the evidence of one operation, which waited for its end.
    const { evidence } = await operate(d, mini, home!, view)
    evidence.services[1] = service(mini.data, home!.id, evidence.word, [there!.id])
    return { ...evidence, backlog }
  }
  const during = await run()
  expect(check(during).behind).toEqual({ sent: rows, drawn: rows })
  expect(changed(during, e => { e.backlog!.rows = {} })).toThrow('no backlog')
  expect(changed(during, e => { e.backlog!.machine = here })).toThrow('no backlog of another machine')

  await writeFile(fifo, 'go')
  rmSync(fifo)
  await until(d.data, 'the backlog stored', m => m[1] === 'copy' && m[2] === there!.id && Number(m[3]) >= heads.get(there!.id)!)
  // Measured the same way after it: a real run, valid but for its condition.
  const after = await run()
  expect(() => check(after)).toThrow('no backlog left')
  delete after.backlog
  check(after)
})
