import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { stats, yearData } from '../../perf/measure'
import { expect, it } from 'vitest'
import { checkFlowPan, checkFlowReads, checkFlowTiming, deliveryToFrame, flowPanFrames } from '../../perf/flowChecks'

const healthyFrames = Array.from({ length: 600 }, (_, k) => (k + 1) * 1000 / 60)
const moving = ['start', 'right', 'down', 'left', 'start', 'right']

it('detects a viewport frozen after the first wheel, and accepts a closed path', () => {
  expect(() => flowPanFrames(['start', ...Array(5).fill('right')], healthyFrames)).toThrow(/segment/)
  expect(() => flowPanFrames(['start', 'right', 'down', 'left', 'up', 'start'], healthyFrames)).not.toThrow()
})

it('checks the longest frame and every complete one-second window', () => {
  expect(() => checkFlowPan(flowPanFrames(moving, healthyFrames.map(t => t + 150)))).toThrow(/100 ms/)
  expect(() => checkFlowPan(flowPanFrames(moving, Array.from({ length: 250 }, (_, k) => (k + 1) * 40)))).toThrow(/30 frames/)
})

it('requires the measured p95 to meet one second', () => {
  expect(stats([1, 2, 3])).toEqual({ n: 3, p50: 2, max: 3 })
  expect(() => checkFlowTiming(Array(49).fill(0))).toThrow(/50 samples/)
  expect(() => checkFlowTiming(Array(50).fill(2000))).toThrow(/1000 ms/)
  const atLimit = Array(50).fill(1000)
  atLimit.fill(2000, 48)
  expect(() => checkFlowTiming(atLimit)).not.toThrow()
})

it('requires a task read of the open flow and catches another view refreshing too', () => {
  const mine = '/api/intents/open/tasks'
  expect(() => checkFlowReads('open', [])).toThrow(/no task read/)
  expect(() => checkFlowReads('open', ['/api/intents/open', mine, mine])).not.toThrow()
  expect(() => checkFlowReads('open', ['/api/intents/open'])).toThrow(/no task read/)
  for (const other of ['/api/intents/other', '/api/intents/other/tasks', '/api/projects/p/sidebar', '/api/machines']) {
    expect(() => checkFlowReads('open', [mine, other])).toThrow(other)
  }
  expect(() => checkFlowReads('open', [mine])).not.toThrow()
})

it('refuses a small seed even when its directory is named year', () => {
  const data = mkdtempSync(join(tmpdir(), 'year'))
  const db = new DatabaseSync(join(data, 'workriver.sqlite'))
  try {
    db.exec('CREATE TABLE task(id); CREATE TABLE message(id);')
    expect(yearData(data)).toBe(false)
    db.exec('WITH RECURSIVE n(i) AS (VALUES (1) UNION ALL SELECT i+1 FROM n WHERE i<30000) INSERT INTO task SELECT i FROM n')
    expect(yearData(data)).toBe(false)
    db.exec('WITH RECURSIVE n(i) AS (VALUES (1) UNION ALL SELECT i+1 FROM n WHERE i<500000) INSERT INTO message SELECT i FROM n')
    expect(yearData(data)).toBe(true)
  } finally {
    db.close()
    rmSync(data, { recursive: true, force: true })
  }
})

it('times the requested task from its delivered row to its frame', () => {
  const data = mkdtempSync(join(tmpdir(), 'delivery'))
  const db = new DatabaseSync(join(data, 'workriver.sqlite'))
  try {
    db.exec(`
      CREATE TABLE task(id, state, updated_at);
      INSERT INTO task VALUES ('other', 'delivered', '2026-01-01T00:00:00.000Z'),
                              ('mine', 'doing', '2026-01-01T00:00:01.000Z');
    `)
    const drawn = Date.parse('2026-01-01T00:00:01.750Z')
    expect(() => deliveryToFrame(data, 'mine', drawn)).toThrow(/Invalid delivery timing/)
    db.exec("UPDATE task SET state = 'delivered', updated_at = '2026-01-01T00:00:01.400Z' WHERE id = 'mine'")
    expect(deliveryToFrame(data, 'mine', drawn)).toBe(350)
  } finally {
    db.close()
    rmSync(data, { recursive: true, force: true })
  }
})
