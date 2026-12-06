import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { p95, stats, yearData } from '../../perf/measure'
import { expect, it, vi } from 'vitest'
import requiredData from '../../perf/requiredData'
import { checkFlowPan, checkFlowReads, flowUpdateTiming, updateToFrame, flowPanFrames } from '../../perf/flowChecks'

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

it('reports p95 from at least fifty observations', () => {
  expect(stats([1, 2, 3])).toEqual({ n: 3, p50: 2, max: 3 })
  expect(() => p95(Array(49).fill(0))).toThrow(/50 samples/)
  const samples = Array(50).fill(1000)
  samples.fill(2000, 48)
  expect(p95(samples)).toBe(1000)
})

it('reports update-to-frame samples and leaves commit-to-frame unmeasured', () => {
  const samples = Array(50).fill(2000)
  expect(flowUpdateTiming(samples)).toEqual({
    update_to_frame_ms: stats(samples),
    commit_to_frame_ms: 'not measured',
  })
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

it('fails a required run on the default small data and allows a diagnostic run', () => {
  try {
    vi.stubEnv('PERF_DATA', undefined)
    vi.stubEnv('PERF_DIAGNOSTIC', undefined)
    expect(requiredData).toThrow(/blocking tier requires the full year/)
    vi.stubEnv('PERF_DIAGNOSTIC', '1')
    expect(requiredData).not.toThrow()
  } finally {
    vi.unstubAllEnvs()
  }
})

it('requires the long main channels and the large graph in the measured database', () => {
  const data = mkdtempSync(join(tmpdir(), 'year'))
  const db = new DatabaseSync(join(data, 'workriver.sqlite'))
  try {
    db.exec(`
      CREATE TABLE intent(id INTEGER PRIMARY KEY);
      CREATE TABLE task(id INTEGER PRIMARY KEY, intent_id);
      CREATE TABLE line(intent_id);
      CREATE TABLE finding(task_id);
      CREATE TABLE message(intent_id, thread_root);
      CREATE TEMP TABLE series AS WITH RECURSIVE nums(n) AS (VALUES (1) UNION ALL SELECT n+1 FROM nums WHERE n<500000) SELECT n FROM nums;
      INSERT INTO intent SELECT n FROM series WHERE n<=100;
      INSERT INTO task SELECT n, 1+n%100 FROM series WHERE n<=30000;
      INSERT INTO line SELECT 1 FROM series WHERE n<=120;
      INSERT INTO finding SELECT 100 FROM series WHERE n<=4000;
      INSERT INTO message SELECT 1+n%100, NULL FROM series;
    `)
    expect(yearData(data)).toBe(false)
    db.exec('UPDATE task SET intent_id=1 WHERE id<=1500')
    expect(yearData(data)).toBe(false)
    db.exec('UPDATE message SET intent_id=1 WHERE rowid<=60000')
    expect(yearData(data)).toBe(false)
    db.exec('UPDATE message SET intent_id=2+(rowid%5) WHERE rowid BETWEEN 60001 AND 120000')
    expect(yearData(data)).toBe(true)
    db.exec('UPDATE task SET intent_id=1+id%100')
    expect(yearData(data)).toBe(false)
    db.exec('UPDATE task SET intent_id=1 WHERE id<=1500')
    db.exec('UPDATE message SET thread_root=1 WHERE intent_id=1')
    expect(yearData(data)).toBe(false)
    db.exec('UPDATE message SET thread_root=NULL; UPDATE line SET intent_id=2')
    expect(yearData(data)).toBe(false)
    db.exec('UPDATE line SET intent_id=1; UPDATE finding SET task_id=1501')
    expect(yearData(data)).toBe(false)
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
    expect(() => updateToFrame(data, 'mine', drawn)).toThrow(/Invalid delivery timing/)
    db.exec("UPDATE task SET state = 'delivered', updated_at = '2026-01-01T00:00:01.400Z' WHERE id = 'mine'")
    expect(updateToFrame(data, 'mine', drawn)).toBe(350)
  } finally {
    db.close()
    rmSync(data, { recursive: true, force: true })
  }
})
