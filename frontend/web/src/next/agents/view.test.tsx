// The agent the address names (page.md 5.3): read alone once the lists no longer hold it. A
// definitive refusal of that read is shown; the agent as last known stays only while the read
// is on its way or the service cannot be reached.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Refused, Unreachable } from '../api/client'
import { Live } from '../api/live'
import type { Agent } from '../api/types'
import { LiveContext } from '../api/useLive'
import type { Intent } from '../api/types'
import { AgentsView, Picked } from './View'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const svc = vi.hoisted(() => ({ agent: (): Promise<unknown> => new Promise(() => {}), live: [] as unknown[], mounts: 0, reads: { agents: 0, tasks: 0 } }))
vi.mock('../api/calls', () => ({
  agent: () => svc.agent(),
  liveAgents: async () => {
    svc.reads.agents++
    return svc.live
  },
  tasks: async () => {
    svc.reads.tasks++
    return []
  },
}))
// The output is its own (rows.test.tsx, reads.test.ts): here which agent it is drawn for, how
// often it was made, and whether its waiting list is open (folded by its own button).
vi.mock('./output/Output', async () => {
  const { useEffect } = await import('react')
  return {
    Output: ({ agent, waiting, onWaiting }: { agent: Agent; waiting: boolean; onWaiting: (open: boolean) => void }) => {
      useEffect(() => {
        svc.mounts++
      }, [])
      return (
        <button type="button" data-output-of={agent.id} aria-expanded={waiting} onClick={() => onWaiting(!waiting)}>
          fold
        </button>
      )
    },
  }
})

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
        <Picked id="a1" listed={listed} tasks={[]} intentNo={1} nameOf={x => x} waiting={false} onWaiting={() => {}} onMessage={() => {}} />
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

describe("the picked agent's line", () => {
  const intent = { id: 'i', no: 14 } as Intent
  const waits = { ...a1, waits: { held: null, waiting: 2 } }
  const view = () =>
    act(async () =>
      root.render(
        <LiveContext.Provider value={live}>
          <TooltipProvider>
            <AgentsView address={{ kind: 'intent', project: 'p', intent: 'i', view: 'agents', agent: 'a1' }} parts={{ intent }} />
          </TooltipProvider>
        </LiveContext.Provider>,
      ),
    )
  const count = () => host.querySelector<HTMLButtonElement>('li[data-agent="a1"] [data-waiting] button')!
  const list = () => host.querySelector<HTMLButtonElement>('[data-output-of="a1"]')!

  it('"N waiting" opens its waiting list every time, after the list was folded too, and the output stays the one it was', async () => {
    svc.live = [waits]
    svc.mounts = 0
    await view()
    expect(list().getAttribute('aria-expanded')).toBe('false')
    await act(async () => count().click())
    expect(list().getAttribute('aria-expanded')).toBe('true')
    await act(async () => list().click())
    expect(list().getAttribute('aria-expanded')).toBe('false')
    await act(async () => count().click())
    expect(list().getAttribute('aria-expanded')).toBe('true')
    expect(svc.mounts).toBe(1)
  })

  it('the message it is held at is a link to it in the conversation', async () => {
    svc.live = [{ ...a1, waits: { held: { message: 'm7', since: new Date().toISOString() }, waiting: 1 } }]
    await view()
    await act(async () => host.querySelector<HTMLButtonElement>('[data-held] [data-message-link="m7"]')!.click())
    expect(window.location.hash).toBe('#m-m7')
  })
})

describe("the agents view's reads", () => {
  it('reads the agents on agents and deliveries notices, the tasks on work notices only', async () => {
    svc.live = [a1]
    svc.reads = { agents: 0, tasks: 0 }
    await act(async () =>
      root.render(
        <LiveContext.Provider value={live}>
          <TooltipProvider>
            <AgentsView address={{ kind: 'intent', project: 'p', intent: 'i', view: 'agents' }} parts={{ intent: { id: 'i', no: 14 } as Intent }} />
          </TooltipProvider>
        </LiveContext.Provider>,
      ),
    )
    expect(svc.reads).toEqual({ agents: 1, tasks: 1 })
    // One notice at a time, each after the interval between two reads of a view (live.ts).
    for (const kind of ['agents', 'deliveries', 'work'] as const) {
      await act(() => new Promise(r => setTimeout(r, 250)))
      await act(async () => live.notice({ kinds: [kind] }))
    }
    await act(() => new Promise(r => setTimeout(r, 50)))
    expect(svc.reads).toEqual({ agents: 3, tasks: 2 })
  })
})
