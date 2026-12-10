// The agent the address names (page.md 5.3): read alone once the lists no longer hold it. A
// definitive refusal of that read is shown; the agent as last known stays only while the read
// is on its way or the service cannot be reached.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { Refused, Unreachable } from '../api/client'
import { Live } from '../api/live'
import type { Agent } from '../api/types'
import { LiveContext } from '../api/useLive'
import { Picked } from './View'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const svc = vi.hoisted(() => ({ agent: (): Promise<unknown> => new Promise(() => {}) }))
vi.mock('../api/calls', () => ({ agent: () => svc.agent() }))
// The output is its own (rows.test.tsx, reads.test.ts): here only which agent it is drawn for.
vi.mock('./output/Output', () => ({ Output: ({ agent }: { agent: Agent }) => <p data-output-of={agent.id} /> }))

const a1: Agent = {
  id: 'a1', machine: 'm', project: 'p', intent: 'i', role: 'worker', name: 'worker-3', harness: 'codex', model: null, generation: 2, turn: 7,
  state: 'idle', state_since_ms: 1000, unusable_reason: null, unusable_since_ms: null, started_by: { kind: 'user' }, start_error: null,
  runs_model: null, runs_version: null, closed_generation: null, blind: null, situation: { row: 15 },
}

let root: Root, host: HTMLDivElement
beforeEach(() => {
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

const live = new Live({ hidden: () => false }, () => 0)
const show = (listed: Agent[]) =>
  act(async () =>
    root.render(
      <LiveContext.Provider value={live}>
        <Picked id="a1" listed={listed} tasks={[]} intentNo={1} nameOf={x => x} waiting={false} onMessage={() => {}} />
      </LiveContext.Provider>,
    ),
  )

describe('the picked agent, read alone', () => {
  it('a definitive refusal is shown, not the agent as last known', async () => {
    await show([a1])
    expect(host.querySelector('[data-output-of="a1"]')).not.toBeNull()
    svc.agent = () => Promise.reject(new Refused(404, { kind: 'not_found', code: 'agents.not_found', params: {}, message: 'no such agent' }))
    await show([])
    expect(host.querySelector('[data-output-of]')).toBeNull()
    expect(host.querySelector('[data-not-here]')).not.toBeNull()
  })

  it('while the service cannot be reached, the agent as last known stays', async () => {
    await show([a1])
    svc.agent = () => Promise.reject(new Unreachable())
    await show([])
    expect(host.querySelector('[data-output-of="a1"]')).not.toBeNull()
  })
})
