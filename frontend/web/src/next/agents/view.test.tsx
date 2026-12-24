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
import type { Agent } from '../api/wire'
import { LiveContext } from '../api/useLive'
import type { Intent } from '../api/wire'
import { SharedAgents } from '../chat/agents'
import { AgentsView, Picked } from './View'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const svc = vi.hoisted(() => ({ agent: (): Promise<unknown> => new Promise(() => {}), live: [] as unknown[], mounts: 0, stops: [] as unknown[][], wait: null as Promise<void> | null, reads: { agents: 0, tasks: 0, closed: 0 } }))
vi.mock('../api/calls', () => ({
  agent: () => svc.agent(),
  liveAgents: async () => {
    svc.reads.agents++
    return svc.live
  },
  stopTurn: async (...args: unknown[]) => {
    svc.stops.push(args)
    await svc.wait
    throw new Error('refused')
  },
  tasks: async () => {
    svc.reads.tasks++
    return []
  },
  closedAgents: async () => {
    svc.reads.closed++
    return []
  },
}))

/** The page's one read of the conversation's agents (App.tsx), as the agents view finds it. */
let named: Agent[] = []
const shared = () => ({ project: 'p', intent: 'i', agents: { byId: new Map(named.map(a => [a.id, a])), error: undefined, retry: () => {} } })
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
  runs_model: null, runs_version: null, closed_generation: null, blind: null, start_again: false, situation: { row: 'idle' },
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
            <SharedAgents.Provider value={shared()}>
            <AgentsView address={{ kind: 'intent', project: 'p', intent: 'i', view: 'agents', agent: 'a1' }} parts={{ intent }} />
            </SharedAgents.Provider>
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

  it("shows a file refusal beside just that agent and keeps its other facts", async () => {
    svc.live = [{ ...a1, file_refusal: 'older', unusable_reason: 'quota', unusable_since_ms: 500 }, { ...a1, id: 'a2', name: 'worker-4' }]
    await view()
    const reason = "this agent's file is older than what was stored from it"
    const row = (id: string) => host.querySelector(`li[data-agent="${id}"] [data-says]`)!.textContent
    expect(row('a1')).toContain(reason)
    expect(row('a1')).toContain('waiting for quota')
    expect(row('a2')).not.toContain(reason)
  })

  describe('while a button of it is pressed', () => {
    const working = { ...a1, state: 'working', situation: { row: 'working' } }
    const other = { ...working, id: 'a2', name: 'worker-4' }
    const stop = (id = 'a1') => host.querySelector<HTMLButtonElement>(`li[data-agent="${id}"] [data-act="stop"]`)
    const fire = (at: EventTarget, e: Event) => act(async () => void at.dispatchEvent(e))
    const pointer = (type: string) => new PointerEvent(type, { bubbles: true, button: 0 })
    const key = (type: string) => new KeyboardEvent(type, { key: ' ', bubbles: true })
    const later = () => act(async () => { await vi.runOnlyPendingTimersAsync() })
    /** Both agents stop working while the first one's stop is pressed. */
    const changed = async (press: Event) => {
      svc.live = [working, other]
      await view()
      await fire(stop()!, press)
      svc.live = [a1, { ...other, state: 'idle', situation: { row: 'idle' } }]
      await act(async () => live.notice({ kinds: ['agents'] }))
      await later()
    }
    beforeEach(() => {
      svc.stops = []
      svc.wait = null
      vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    })
    afterEach(() => void vi.useRealTimers())

    it('that line alone stays as it was', async () => {
      await changed(pointer('pointerdown'))
      expect(stop()).not.toBeNull()
      expect(stop('a2')).toBeNull()
    })

    it.each([
      ['a release outside the line', () => pointer('pointerdown'), () => fire(document.body, pointer('pointerup'))],
      ['a release outside the window', () => pointer('pointerdown'), () => fire(window, pointer('pointerup'))],
      ['a cancel', () => pointer('pointerdown'), () => fire(document.body, pointer('pointercancel'))],
      ['a context menu', () => pointer('pointerdown'), () => fire(document.body, new Event('contextmenu', { bubbles: true }))],
      ['the window losing focus', () => pointer('pointerdown'), () => fire(window, new Event('blur'))],
      ['the key let go', () => key('keydown'), () => fire(document.body, key('keyup'))],
    ])('%s ends it, and the line says what was read meanwhile', async (_, press, end) => {
      await changed(press())
      expect(stop()).not.toBeNull()
      await end()
      // The click comes in the release's own task: the button is still there for it.
      expect(stop()).not.toBeNull()
      await later()
      expect(stop()).toBeNull()
    })

    it.each([
      ['the focus leaving another button of the page', () => pointer('pointerdown'), () => new FocusEvent('blur')],
      ['another key let go', () => pointer('pointerdown'), () => new KeyboardEvent('keyup', { key: 'Shift', bubbles: true })],
      ['another key let go while Space is held', () => key('keydown'), () => new KeyboardEvent('keyup', { key: 'Shift', bubbles: true })],
      ["another pointer's release", () => pointer('pointerdown'), () => new PointerEvent('pointerup', { bubbles: true, pointerId: 37 })],
    ])('%s ends nothing', async (_, press, other) => {
      await changed(press())
      await fire(host.querySelector('li[data-agent="a2"] [data-pick]')!, other())
      await later()
      expect(stop()).not.toBeNull()
    })

    it.each([
      ['a second pointer, let go first', new PointerEvent('pointerdown', { bubbles: true, pointerId: 37, button: 0 }), [new PointerEvent('pointerup', { pointerId: 37 }), pointer('pointerup')]],
      ['a second pointer, let go last', new PointerEvent('pointerdown', { bubbles: true, pointerId: 37, button: 0 }), [pointer('pointerup'), new PointerEvent('pointerup', { pointerId: 37 })]],
      ['Space, let go first', key('keydown'), [key('keyup'), pointer('pointerup')]],
      ['Space, let go last', key('keydown'), [pointer('pointerup'), key('keyup')]],
    ])('%s: the line stays until both presses are over', async (_, second, [first, last]) => {
      await changed(pointer('pointerdown'))
      await fire(stop()!, second)
      await fire(document.body, first!)
      await later()
      expect(stop()).not.toBeNull()
      await fire(document.body, last!)
      await later()
      expect(stop()).toBeNull()
    })

    it.each([
      ['a context menu', () => fire(document.body, new Event('contextmenu', { bubbles: true }))],
      ['the window losing focus', () => fire(window, new Event('blur'))],
    ])('%s ends every press of it', async (_, end) => {
      await changed(pointer('pointerdown'))
      await fire(stop()!, key('keydown'))
      await end()
      await later()
      expect(stop()).toBeNull()
    })

    it('a Space acts on the button it was pressed on, on no other', async () => {
      await changed(pointer('pointerdown'))
      const close = host.querySelector('li[data-agent="a1"] [data-act="close"]')!
      const letGo = async (at: Element) => {
        await fire(close, key('keydown'))
        const up = new KeyboardEvent('keyup', { key: ' ', bubbles: true, cancelable: true })
        await fire(at, up)
        return !up.defaultPrevented
      }
      expect(await letGo(stop()!)).toBe(false)
      expect(await letGo(close)).toBe(true)
    })

    it("a write's answer is shown once the press is over", async () => {
      svc.live = [working]
      let refuse!: () => void
      svc.wait = new Promise(ok => (refuse = () => ok()))
      await view()
      await act(async () => stop()!.click())
      expect(stop()!.disabled).toBe(true)
      const close = host.querySelector('li[data-agent="a1"] [data-act="close"]')!
      await fire(close, pointer('pointerdown'))
      await act(async () => refuse())
      const alert = () => host.querySelector('li[data-agent="a1"] [role="alert"]')
      expect(alert()).toBeNull()
      expect(stop()!.disabled).toBe(true)
      await fire(document.body, pointer('pointerup'))
      await later()
      expect(alert()).not.toBeNull()
      expect(stop()!.disabled).toBe(false)
    })

    it('the clock changes nothing of it: neither "may be stuck" nor the time', async () => {
      vi.useRealTimers()
      vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'Date'], now: 1_000_000_000 })
      svc.live = [{ ...working, waits: { held: { message: 'm7', since: new Date(Date.now() - 29_000).toISOString() }, waiting: 0 } }]
      await view()
      const line = () => host.querySelector('li[data-agent="a1"]')!
      const before = line().textContent
      await fire(stop()!, pointer('pointerdown'))
      await act(async () => { await vi.advanceTimersByTimeAsync(120_000) })
      await act(async () => live.notice({ kinds: ['agents'] }))
      expect(line().textContent).toBe(before)
      expect(line().querySelector('[data-stuck]')).toBeNull()
      await fire(document.body, pointer('pointerup'))
      await act(async () => { await vi.advanceTimersByTimeAsync(0) })
      expect(line().querySelector('[data-stuck]')).not.toBeNull()
    })

    it('a line that goes away while pressed comes back as it is then', async () => {
      await changed(pointer('pointerdown'))
      svc.live = []
      await act(async () => live.notice({ kinds: ['agents'] }))
      await later()
      expect(stop()).toBeNull()
      svc.live = [a1]
      await act(async () => live.notice({ kinds: ['agents'] }))
      await later()
      expect(host.querySelector('li[data-agent="a1"]')).not.toBeNull()
      expect(stop()).toBeNull()
    })

    it("the act pressed is sent as it was seen, and the service's refusal is shown though the line offers nothing any more", async () => {
      svc.live = [working]
      await view()
      await fire(stop()!, pointer('pointerdown'))
      svc.live = [{ ...a1, situation: { row: 'closing' } }]
      await act(async () => live.notice({ kinds: ['agents'] }))
      await later()
      await fire(stop()!, pointer('pointerup'))
      await act(async () => stop()!.click())
      await later()
      expect(svc.stops).toEqual([['a1', { generation: 2, turn: 7 }]])
      expect(stop()).toBeNull()
      expect(host.querySelector('li[data-agent="a1"] [role="alert"]')).not.toBeNull()
    })
  })

  it('the message it is held at is a link to it in the conversation', async () => {
    svc.live = [{ ...a1, waits: { held: { message: 'm7', since: new Date().toISOString() }, waiting: 1 } }]
    await view()
    await act(async () => host.querySelector<HTMLButtonElement>('[data-held] [data-message-link="m7"]')!.click())
    expect(window.location.hash).toBe('#m-m7')
  })
})

describe("the agents view's reads", () => {
  it('reads start_again on agent, delivery and team changes, the tasks on work notices only', async ({ onTestFinished }) => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    onTestFinished(() => { vi.useRealTimers() })
    svc.live = [a1]
    svc.reads = { agents: 0, tasks: 0, closed: 0 }
    await act(async () =>
      root.render(
        <LiveContext.Provider value={live}>
          <TooltipProvider>
            <SharedAgents.Provider value={shared()}>
            <AgentsView address={{ kind: 'intent', project: 'p', intent: 'i', view: 'agents' }} parts={{ intent: { id: 'i', no: 14 } as Intent }} />
            </SharedAgents.Provider>
          </TooltipProvider>
        </LiveContext.Provider>,
      ),
    )
    expect(svc.reads).toEqual({ agents: 1, tasks: 1, closed: 0 })
    // One notice at a time, each after the interval between two reads of a view (live.ts).
    for (const kind of ['agents', 'deliveries', 'work'] as const) {
      await act(async () => { await vi.runOnlyPendingTimersAsync() })
      await act(async () => live.notice({ kinds: [kind] }))
    }
    expect(svc.reads).toEqual({ agents: 4, tasks: 2, closed: 0 })
  })
})

describe("the agents view's closed ones", () => {
  it("are the conversation's one read of its names, of this intent and closed; unfolding reads nothing", async () => {
    const closed = { ...a1, id: 'c1', name: 'worker-9', state: 'closed' as const, closed_generation: 1, situation: { row: 'closed' as const, by: { kind: 'workriver' as const } } }
    named = [a1, closed, { ...closed, id: 'c2', name: 'worker-8', intent: 'other' }]
    svc.live = [a1]
    svc.reads = { agents: 0, tasks: 0, closed: 0 }
    await act(async () =>
      root.render(
        <LiveContext.Provider value={live}>
          <TooltipProvider>
            <SharedAgents.Provider value={shared()}>
              <AgentsView address={{ kind: 'intent', project: 'p', intent: 'i', view: 'agents' }} parts={{ intent: { id: 'i', no: 14 } as Intent }} />
            </SharedAgents.Provider>
          </TooltipProvider>
        </LiveContext.Provider>,
      ),
    )
    const fold = host.querySelector<HTMLButtonElement>('[data-closed-fold]')!
    expect(host.querySelector('[data-closed]')).toBeNull()
    await act(async () => fold.click())
    expect([...host.querySelectorAll('[data-closed] > li')].map(l => l.getAttribute('data-agent'))).toEqual(['c1'])
    expect(svc.reads.closed).toBe(0)
    named = []
  })
})
