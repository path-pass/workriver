// The machines' pure parts: the processes' two groups, and the load's lines over the hour.
import { describe, expect, it } from 'vitest'
import type { Listed, Sample } from '../api/wire'
import { path } from './Load'
import { groups } from './Processes'

const p = (pid: number, agent: string, listed: Listed['listed']): Listed => ({ machine: 'here', pid, start: pid, boot: 'b', found: 'record', agent, sidecar: false, fence: null, command: 'x', listed })

describe("a machine's processes", () => {
  it("its agents' runs by agent, in the order listed; the leftovers apart, whatever left them", () => {
    const g = groups([p(1, 'a', 'generation'), p(2, 'b', 'leftover'), p(3, 'c', 'generation'), p(4, 'a', 'generation'), p(5, 'c', 'harness_left')])
    expect(g.agents.map(([a, ps]) => [a, ps.map(x => x.pid)])).toEqual([['a', [1, 4]], ['c', [3]]])
    expect(g.leftovers.map(x => x.pid)).toEqual([2, 5])
  })
})

describe("a machine's load", () => {
  const s = (at: number, cpu: number | null): Sample => ({ at, cpu, mem_used: 1, mem_total: 2, swap_used: 0, swap_total: 0, disks: [] })
  it('the hour up to the newest sample, broken where a reading is missing or more than two steps apart', () => {
    const end = 3_600_000
    const d = path([s(0, 0), s(15_000, 50), s(30_000, null), s(45_000, 100), s(end - 15_000, 10), s(end, 20)], x => x.cpu, 15)
    const moves = d.split(' ').filter(x => x.startsWith('M')).length
    // A start, one after the missing reading, one after the gap of nearly an hour.
    expect(moves).toBe(3)
    expect(d.startsWith('M0.0 31.5')).toBe(true)
    expect(d.endsWith('L240.0 25.3')).toBe(true)
  })
})
