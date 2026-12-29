// An agent's processes (page.md 5.3, W30): every process listed can be ended, as the service
// decides (it ends those found by their maker's record too); the end asks once, about the list
// it was opened with.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { Refused } from '../../api/client'
import type { Agent, Listed, Processes as Read } from '../../api/wire'
import { Live, READ_EVERY_MS } from '../../api/live'
import { LiveContext } from '../../api/useLive'
import { Processes } from './Processes'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const svc = vi.hoisted(() => ({ reads: [] as Read[], swept: [] as unknown[][], receipts: 0, receipt: null as unknown, refuse: null as unknown }))
vi.mock('../../api/calls', () => ({
  agentProcesses: async () => svc.reads.shift()!,
  sweep: async (...args: unknown[]) => {
    svc.swept.push(args)
    return { sweep: { id: 's1' } }
  },
  sweepState: () => {
    svc.receipts++
    if (svc.refuse !== null) return Promise.reject(svc.refuse)
    return svc.receipt === null ? new Promise(() => {}) : Promise.resolve(svc.receipt)
  },
}))

const agent: Agent = {
  id: 'a1', machine: 'm', project: 'p', intent: 'i', role: 'worker', name: 'worker-3', harness: 'codex', model: null, generation: 2, turn: 7,
  state: 'closed', state_since_ms: 1000, unusable_reason: null, unusable_since_ms: null, started_by: { kind: 'user' }, start_error: null,
  runs_model: null, runs_version: null, closed_generation: 2, blind: null, start_again: false, situation: { row: 'close_harness_runs' },
}
const proc = (pid: number, more: Partial<Listed> = {}): Listed => ({
  machine: 'm', pid, start: 1_700_000_000_000_000, boot: 'b', found: { marker: 'a1:2' }, agent: 'a1', sidecar: false, fence: 2, command: `cmd ${pid}`, listed: 'generation', ...more,
})
const ended = (machine = 'm', start = '1700000000000000', boot = 'b') => ({
  id: 's1', machine, processes: [proc(5, { machine, boot })], progress: 'confirmed', word: 'took_effect',
  report: { ended: [{ pid: 5, start, marker: 'a1:2' }], alive: [], unverifiable: [], incomplete: [] },
})

let root: Root, host: HTMLDivElement, live: Live
beforeEach(() => {
  svc.reads = []
  svc.swept = []
  svc.receipts = 0
  svc.receipt = null
  svc.refuse = null
  live = new Live({ hidden: () => false }, () => 0)
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
  vi.useRealTimers()
})

const show = async (shown = agent) => {
  await act(async () => root.render(<LiveContext.Provider value={live}><Processes agent={shown} /></LiveContext.Provider>))
}
const button = (text: string) => [...document.querySelectorAll('button')].find(b => b.textContent === text)!

describe("an agent's processes", () => {
  it('process_target discards a pending confirmation when the agent moves', async () => {
    svc.reads = [
      { items: [proc(5)], complete: true },
      { items: [proc(5, { machine: 'far', command: 'remote' })], complete: true },
    ]
    await show()
    await act(async () => host.querySelector<HTMLButtonElement>('[data-act="sweep"]')!.click())
    expect(document.querySelector('[role="dialog"]')).not.toBeNull()
    await show({ ...agent, machine: 'far' })
    expect(document.querySelector('[role="dialog"]')).toBeNull()
    expect(host.textContent).toContain('remote')
  })

  it.each([
    ['far', '1700000000000000', 'b'],
    ['m', '1700000000000001', 'b'],
    ['m', '1700000000000000', 'previous'],
  ])('process_target ignores a receipt for the same pid on %s with start %s, boot %s', async (machine, start, boot) => {
    const p = proc(5)
    svc.reads = [{ items: [p], complete: true }]
    svc.receipt = ended(machine, start, boot)
    await show()
    await act(async () => host.querySelector<HTMLButtonElement>('[data-act="sweep"]')!.click())
    await act(async () => button('End them').click())
    expect(svc.swept).toEqual([['m', [p]]])
    expect(svc.receipts).toBe(1)
    expect(host.querySelector('[data-pid="5"] [data-said]')).toBeNull()
  })

  it('process_target refuses a process read from a different machine', async () => {
    svc.reads = [{ items: [proc(5, { machine: 'far' })], complete: true }]
    await show()
    expect(host.querySelector('[data-act="sweep"]')).toBeNull()
    expect(host.querySelector('[data-failed]')).not.toBeNull()
  })

  it("lists one its harness left, found by its maker's record, with an end like every other", async () => {
    const left = proc(7319, { found: 'record', listed: 'harness_left', sidecar: false })
    svc.reads = [{ items: [left], complete: true }]
    await show()
    expect(host.textContent).not.toContain('by hand')
    await act(async () => host.querySelector<HTMLButtonElement>('[data-act="sweep"]')!.click())
    await act(async () => button('End them').click())
    expect(svc.swept).toEqual([['m', [left]]])
  })

  it('a list read again under the open dialog that has not all of them: nothing is sent, and it says so', async () => {
    const first = [proc(1), proc(2)]
    svc.reads = [{ items: first, complete: true }, { items: [proc(3)], complete: true }]
    await show()
    await act(async () => host.querySelector<HTMLButtonElement>('[data-act="sweep"]')!.click())
    await act(async () => host.querySelector<HTMLButtonElement>('[data-read-again]')!.click())
    expect(host.querySelector('[data-pid="3"]')).not.toBeNull()
    expect(button('End them').disabled).toBe(true)
    expect(document.querySelector('[role="dialog"] [data-invalid]')!.textContent).not.toBe('')
    await act(async () => void document.querySelector('[role="dialog"] form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })))
    expect(svc.swept).toEqual([])
  })

  it('started again: the list stays as it was read, says of which start it is, and cannot be ended until it is read again', async () => {
    const old = [proc(1), proc(2)]
    svc.reads = [{ items: old, complete: true }, { items: [proc(3)], complete: true }]
    await show()
    const previous = () => host.querySelector('[data-previous]:not(.invisible)')
    const end = () => host.querySelector<HTMLButtonElement>('[data-act="sweep"]')!
    expect([previous(), end().disabled]).toEqual([null, false])
    await show({ ...agent, generation: 3 })
    expect(svc.reads, 'nothing is read by itself').toHaveLength(1)
    expect([...host.querySelectorAll('[data-pid]')].map(p => p.getAttribute('data-pid'))).toEqual(['1', '2'])
    expect([previous()?.textContent, end().disabled]).toEqual(['previous start', true])
    await act(async () => host.querySelector<HTMLButtonElement>('[data-read-again]')!.click())
    expect([...host.querySelectorAll('[data-pid]')].map(p => p.getAttribute('data-pid'))).toEqual(['3'])
    expect([previous(), end().disabled]).toEqual([null, false])
  })

  it('started again: no row of the old list says "its run", its room kept; what an earlier run left still says so', async () => {
    svc.reads = [{ items: [proc(1), proc(2, { listed: 'leftover' })], complete: true }, { items: [proc(3)], complete: true }]
    await show()
    const words = () => [...document.querySelectorAll('[data-listed]')].map(w => [w.textContent, w.classList.contains('invisible')])
    expect(words()).toEqual([['its run', false], ['left from a run before', false]])
    await act(async () => host.querySelector<HTMLButtonElement>('[data-act="sweep"]')!.click())
    await show({ ...agent, generation: 3 })
    expect(words(), 'in the list, and in the question open on it').toEqual(Array(2).fill([['its run', true], ['left from a run before', false]]).flat())
    await act(async () => button('Cancel').click())
    await act(async () => host.querySelector<HTMLButtonElement>('[data-read-again]')!.click())
    expect(words()).toEqual([['its run', false]])
  })

  it('started again while the end is being asked: nothing is sent, and it says so', async () => {
    svc.reads = [{ items: [proc(1)], complete: true }]
    await show()
    await act(async () => host.querySelector<HTMLButtonElement>('[data-act="sweep"]')!.click())
    expect(button('End them').disabled).toBe(false)
    await show({ ...agent, generation: 3 })
    expect(button('End them').disabled).toBe(true)
    expect(document.querySelector('[role="dialog"] [data-invalid]')!.textContent).toContain('The list has changed')
    await act(async () => void document.querySelector('[role="dialog"] form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })))
    expect(svc.swept).toEqual([])
  })

  it('started again before the read answered: what it answers is of the start it was asked in', async () => {
    let answer = (_: Read) => {}
    svc.reads = [new Promise<Read>(ok => (answer = ok)) as unknown as Read]
    await show()
    await show({ ...agent, generation: 3 })
    await act(async () => answer({ items: [proc(1)], complete: true }))
    expect(host.querySelector('[data-previous]:not(.invisible)')).not.toBeNull()
  })

  it("says why the sweep's receipt could not be read, and reads it again when asked", async () => {
    vi.useFakeTimers()
    const p = proc(5)
    svc.reads = [{ items: [p], complete: true }]
    svc.refuse = new Refused(403, { kind: 'not_allowed', code: 'not_allowed', params: {}, message: 'no' })
    await show()
    await act(async () => host.querySelector<HTMLButtonElement>('[data-act="sweep"]')!.click())
    await act(async () => button('End them').click())
    const failed = host.querySelector('[data-sweep-failed] [data-failed]')
    expect(failed).not.toBeNull()
    const read = svc.receipts
    svc.refuse = null
    svc.receipt = ended()
    // Reads of one view are spaced (api/live.ts): past that, the read asked for runs.
    act(() => { vi.advanceTimersByTime(READ_EVERY_MS) })
    await act(async () => failed!.querySelector('button')!.click())
    expect(svc.receipts).toBe(read + 1)
    expect(host.querySelector('[data-pid="5"] [data-said]')!.textContent).toBe('ended')
    expect(host.querySelector('[data-sweep-failed]')).toBeNull()
  })

  it("says each process's word from the sweep's report, and reads the receipt no more once its report came", async () => {
    vi.useFakeTimers()
    const p = proc(5)
    svc.reads = [{ items: [p], complete: true }]
    svc.receipt = ended()
    await show()
    await act(async () => host.querySelector<HTMLButtonElement>('[data-act="sweep"]')!.click())
    await act(async () => button('End them').click())
    expect(host.querySelector('[data-pid="5"] [data-said]')!.textContent).toBe('ended')
    const read = svc.receipts
    act(() => { vi.advanceTimersByTime(READ_EVERY_MS) })
    await act(async () => live.notice({ kinds: ['inputs'] }))
    expect(svc.receipts).toBe(read)
    expect(host.querySelector('[data-pid="5"] [data-said]')!.textContent).toBe('ended')
  })

  it("draws a command line's control and direction characters as symbols", async () => {
    svc.reads = [{ items: [proc(6, { command: 'sh -c \u001b[2J\u202etxt.exe' })], complete: false, incomplete: ['/proc/7: \u0007denied'] }]
    await show()
    expect(host.querySelector('[data-pid="6"]')!.textContent).toContain('sh -c ␛[2J⟨U+202E⟩txt.exe')
    expect(host.textContent).toContain('/proc/7: ␇denied')
  })

  it("draws a command line's joiner between pictographs as its code point (no emoji exception)", async () => {
    svc.reads = [{ items: [proc(6, { command: 'ls \u00a9\u200d\u00ae' })], complete: true }]
    await show()
    expect(host.querySelector('[data-pid="6"]')!.textContent).toContain('ls \u00a9⟨U+200D⟩\u00ae')
  })
})
