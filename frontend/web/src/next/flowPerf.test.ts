import { expect, it } from 'vitest'
import { checkFlowPan, checkFlowReads, checkFlowTiming } from '../../perf/flowChecks'

const healthyFrames = Array.from({ length: 600 }, (_, k) => (k + 1) * 1000 / 60)
const moving = ['start', 'right', 'down', 'left', 'start', 'right']

it('detects a viewport frozen after the first wheel, and accepts a closed path', () => {
  expect(() => checkFlowPan(['start', ...Array(5).fill('right')], healthyFrames)).toThrow(/segment/)
  expect(() => checkFlowPan(['start', 'right', 'down', 'left', 'up', 'start'], healthyFrames)).not.toThrow()
})

it('checks the longest frame and every complete one-second window', () => {
  expect(() => checkFlowPan(moving, healthyFrames.map(t => t + 150))).toThrow(/100 ms/)
  expect(() => checkFlowPan(moving, Array.from({ length: 250 }, (_, k) => (k + 1) * 40))).toThrow(/30 frames/)
})

it('requires the measured p95 to meet one second', () => {
  expect(() => checkFlowTiming([2000])).toThrow(/1000 ms/)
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
