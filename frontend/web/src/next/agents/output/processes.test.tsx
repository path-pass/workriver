// An agent's processes (page.md 5.3, W30): every process listed can be ended, as the service
// decides (it ends those found by their maker's record too); the end asks once, about the list
// it was opened with.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import type { Agent, Listed, Processes as Read } from '../../api/types'
import { Live } from '../../api/live'
import { LiveContext } from '../../api/useLive'
import { Processes } from './Processes'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const svc = vi.hoisted(() => ({ reads: [] as Read[], swept: [] as unknown[][] }))
vi.mock('../../api/calls', () => ({
  agentProcesses: async () => svc.reads.shift()!,
  sweep: async (...args: unknown[]) => {
    svc.swept.push(args)
    return { sweep: { id: 's1' } }
  },
  sweepState: () => new Promise(() => {}),
}))

const agent: Agent = {
  id: 'a1', machine: 'm', project: 'p', intent: 'i', role: 'worker', name: 'worker-3', harness: 'codex', model: null, generation: 2, turn: 7,
  state: 'closed', state_since_ms: 1000, unusable_reason: null, unusable_since_ms: null, started_by: { kind: 'user' }, start_error: null,
  runs_model: null, runs_version: null, closed_generation: 2, blind: null, situation: { row: 2 },
}
const proc = (pid: number, more: Partial<Listed> = {}): Listed => ({
  pid, start: 1_700_000_000_000_000, boot: 'b', found: { marker: 'a1:2' }, agent: 'a1', sidecar: false, fence: 2, command: `cmd ${pid}`, listed: 'generation', ...more,
})

let root: Root, host: HTMLDivElement
beforeEach(() => {
  svc.reads = []
  svc.swept = []
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

const show = async () => {
  await act(async () => root.render(<LiveContext.Provider value={new Live({ hidden: () => false }, () => 0)}><Processes agent={agent} /></LiveContext.Provider>))
}
const button = (text: string) => [...document.querySelectorAll('button')].find(b => b.textContent === text)!

describe("an agent's processes", () => {
  it("lists one its harness left, found by its maker's record, with an end like every other", async () => {
    const left = proc(7319, { found: 'record', listed: 'harness_left', sidecar: false })
    svc.reads = [{ items: [left], complete: true }]
    await show()
    expect(host.textContent).not.toContain('by hand')
    await act(async () => host.querySelector<HTMLButtonElement>('[data-act="sweep"]')!.click())
    await act(async () => button('End them').click())
    expect(svc.swept).toEqual([['m', [left]]])
  })

  it('ends the processes the dialog was opened with, though the list was read again under it', async () => {
    const first = [proc(1), proc(2)]
    svc.reads = [{ items: first, complete: true }, { items: [proc(3)], complete: true }]
    await show()
    await act(async () => host.querySelector<HTMLButtonElement>('[data-act="sweep"]')!.click())
    await act(async () => host.querySelector<HTMLButtonElement>('[data-read-again]')!.click())
    expect(host.querySelector('[data-pid="3"]')).not.toBeNull()
    await act(async () => button('End them').click())
    expect(svc.swept).toEqual([['m', first]])
  })
})
