// The agent the address names (page.md 5.3): read alone once the lists no longer hold it. A
// definitive refusal of that read is shown; the agent as last known stays only while the read
// is on its way or the service cannot be reached.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import i18n from 'i18next'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Refused, Unreachable } from '../api/client'
import { Live } from '../api/live'
import type { Agent } from '../api/wire'
import { LiveContext } from '../api/useLive'
import type { Intent } from '../api/wire'
import { readAgents, SharedAgents } from '../chat/agents'
import { Acted } from './acted'
import { AgentsView, Picked } from './View'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const svc = vi.hoisted(() => ({ agent: (): Promise<unknown> => new Promise(() => {}), live: [] as unknown[], project: null as unknown[] | null, closed: [] as unknown[], mounts: 0, stops: [] as unknown[][], wait: null as Promise<void> | null, reads: { agents: 0, tasks: 0, closed: 0 } }))
vi.mock('../api/calls', () => ({
  agent: () => svc.agent(),
  liveAgents: async (_: string, intent?: string) => {
    svc.reads.agents++
    return intent === undefined && svc.project !== null ? svc.project : svc.live
  },
  stopTurn: async (...args: unknown[]) => {
    svc.stops.push(args)
    await svc.wait
    throw new Error('refused')
  },
  startTeamAgain: async () => {
    throw new Refused(422, { kind: 'refused', code: 'work.team_ended', params: {}, message: 'team ended' })
  },
  tasks: async () => {
    svc.reads.tasks++
    return []
  },
  closedAgents: async () => {
    svc.reads.closed++
    return svc.closed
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
        <Picked id="a1" listed={listed} acted={new Acted(() => {})} tasks={[]} intentNo={1} nameOf={x => x} waiting={false} onWaiting={() => {}} onMessage={async () => {}} />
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
  const count = () => host.querySelector<HTMLButtonElement>('li[data-agent="a1"] [data-act="waiting"]')!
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
    const row = (id: string) => host.querySelector(`li[data-agent="${id}"] [data-whole]`)!.textContent
    expect(row('a1')).toContain(reason)
    expect(row('a1')).toContain('waiting for quota')
    expect(host.querySelector('li[data-agent="a1"] [data-more]')!.textContent).toBe('1 more')
    expect(row('a2')).not.toContain(reason)
  })

  it('a close names every missed check beside the state, apart from the processes it found', async () => {
    const outcome = { ended: [], alive: [], unverifiable: [], incomplete: ['process list', 'marker\u202e'] }
    const closed: Agent = { ...a1, state: 'closed', closed_generation: 2, situation: { row: 'closed', by: { kind: 'user' } }, close_outcome: outcome }
    const process = { pid: 42, start: '100', marker: 'worker' }
    const waits = { held: { message: 'message', since: new Date().toISOString() }, waiting: 0 }
    svc.live = []
    named = [
      closed,
      { ...closed, id: 'both', waits, situation: { row: 'closed_running', running: 2 }, close_outcome: { ...outcome, alive: [process], unverifiable: [{ ...process, pid: 43 }] } },
      { ...closed, id: 'unknown', situation: { row: 'closed_running', running: 1 }, close_outcome: { ...outcome, unverifiable: [process] } },
      { ...closed, id: 'alive', situation: { row: 'closed_running', running: 1 }, close_outcome: { ...outcome, alive: [process] } },
      { ...closed, id: 'complete', blind: 't1', close_outcome: { ...outcome, incomplete: [] } },
    ]
    try {
      await view()
      await act(async () => host.querySelector<HTMLButtonElement>('[data-closed-fold]')!.click())
      const row = (id: string, part: string) => host.querySelector(`li[data-agent="${id}"] [data-${part}]`)?.textContent
      expect(row('a1', 'says')).toBe('closed by you')
      expect(row('a1', 'fact')).toBe('could not check at close: process list · marker⟨U+202E⟩')
      expect(row('both', 'says')).toBe('closed; 2 processes are still running')
      expect(row('both', 'fact')).toBe(row('a1', 'fact'))
      expect(row('both', 'whole')).toContain('held at an unconfirmed message')
      expect(row('unknown', 'says')).toBe('closed; 1 process is still running')
      expect(row('alive', 'says')).toBe('closed; 1 process is still running')
      expect(row('alive', 'fact')).toBe(row('a1', 'fact'))
      expect(row('complete', 'fact')).toBe('it stays closed')
      expect(row('complete', 'whole')).not.toContain('blind:')
      expect(row('complete', 'more')).toBeUndefined()
    } finally {
      named = []
    }
  })

  it('a new start does not repeat missed checks from the previous close', async () => {
    svc.live = [{ ...a1, role: 'teamlead', closed_generation: 1, close_outcome: { ended: [], alive: [], unverifiable: [], incomplete: ['process list'] } }]
    await view()
    const line = host.querySelector('li[data-agent="a1"]')!
    expect(line.querySelector('[data-says]')!.textContent).toContain('idle')
    expect(line.querySelector('[data-whole]')!.textContent).not.toContain('process list')
  })

  it('a refused restart names the refusal first and keeps the missed checks in the details', async () => {
    svc.live = []
    named = [{
      ...a1, role: 'teamlead', state: 'closed', closed_generation: 2, start_again: true,
      situation: { row: 'closed', by: { kind: 'user' } },
      close_outcome: { ended: [], alive: [], unverifiable: [], incomplete: ['process list'] },
    }]
    try {
      await view()
      await act(async () => host.querySelector<HTMLButtonElement>('[data-closed-fold]')!.click())
      const line = host.querySelector('li[data-agent="a1"]')!
      await act(async () => line.querySelector<HTMLButtonElement>('[data-act="startAgain"]')!.click())
      expect(line.querySelector('[data-outcome]')!.textContent).toBe('not done')
      expect(line.querySelector('[data-fact]')!.textContent).toBe('The team has ended.')
      expect(line.querySelector('[data-whole]')!.textContent).toContain('could not check at close: process list')
    } finally {
      named = []
    }
  })

  describe('a press on its stop (page.md 10)', () => {
    const working = { ...a1, state: 'working', situation: { row: 'working' } }
    const line = () => host.querySelector('li[data-agent="a1"]')!
    const stop = () => line().querySelector<HTMLButtonElement>('[data-act="stop"]')
    const fire = (at: EventTarget, e: Event) => act(async () => void at.dispatchEvent(e))
    const pointer = (type: string, id = 1) => new PointerEvent(type, { bubbles: true, button: 0, pointerId: id })
    const click = () => fire(line().querySelector('[data-place="stop"]')!, new MouseEvent('click', { bubbles: true, detail: 1 }))
    const key = (type: string, key = ' ') => new KeyboardEvent(type, { key, bubbles: true })
    const toHolder = () => new FocusEvent('focusout', { bubbles: true, relatedTarget: host.querySelector('section[tabindex="-1"]') })
    const read = async (agent: object) => {
      svc.live = [agent]
      await act(async () => { await vi.runOnlyPendingTimersAsync() })
      await act(async () => live.notice({ kinds: ['agents'] }))
    }
    beforeEach(async () => {
      svc.stops = []
      svc.wait = null
      vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
      svc.live = [working]
      await view()
    })
    afterEach(() => void vi.useRealTimers())

    it('the line says what is read meanwhile, the button stays, and the click stops the turn that was pressed', async () => {
      await fire(stop()!, pointer('pointerdown'))
      await read({ ...a1, turn: 8 })
      expect(line().querySelector('[data-says]')!.textContent).toContain('idle')
      expect(stop()).not.toBeNull()
      await fire(stop()!, pointer('pointerup'))
      await click()
      expect(svc.stops).toEqual([['a1', { generation: 2, turn: 7 }]])
      expect(line().querySelector('[data-outcome="not_done"]')).not.toBeNull()
      expect(host.querySelector('[data-announce]')!.textContent).toContain('worker-3: ')
      expect(stop()).toBeNull()
    })

    it.each([
      ['a release elsewhere', () => fire(document.body, pointer('pointerup'))],
      ['a release outside the window', () => fire(window, pointer('pointerup'))],
      ['a context menu', () => fire(document.body, new Event('contextmenu', { bubbles: true }))],
      ['the window losing the focus', () => fire(window, new Event('blur'))],
      ['a cancel', () => fire(stop()!, pointer('pointercancel'))],
      ['the focus moving from it to another control', () => fire(stop()!, new FocusEvent('focusout', { bubbles: true, relatedTarget: line().querySelector('[data-act="close"]') }))],
    ])('%s ends it: the button goes when it is no longer offered', async (_, end) => {
      await fire(stop()!, pointer('pointerdown'))
      await read(a1)
      expect(stop()).not.toBeNull()
      await end()
      expect(stop()).toBeNull()
    })

    it.each([
      ['a context menu', () => fire(document.body, new Event('contextmenu', { bubbles: true }))],
      ['the window losing the focus', () => fire(window, new Event('blur'))],
      ['a cancel', () => fire(stop()!, pointer('pointercancel'))],
    ])('the click the browser still sends after %s does nothing, and the next press is its own', async (_, end) => {
      await fire(stop()!, pointer('pointerdown'))
      await end()
      await click()
      expect(svc.stops).toEqual([])
      await fire(stop()!, pointer('pointerdown'))
      await fire(stop()!, pointer('pointerup'))
      await click()
      expect(svc.stops).toHaveLength(1)
    })

    it.each([
      ['another key let go', () => fire(window, key('keyup', 'Shift'))],
      ["another pointer's release", () => fire(document.body, pointer('pointerup', 37))],
      ['the focus moving from it to what holds it, as WebKit does at a mouse press', () => fire(stop()!, toHolder())],
      ['the focus leaving another button of the page', () => fire(line().querySelector('[data-pick]')!, new FocusEvent('blur'))],
    ])('%s ends nothing', async (_, other) => {
      await fire(stop()!, pointer('pointerdown'))
      await read(a1)
      await other()
      await act(async () => { await vi.runOnlyPendingTimersAsync() })
      expect(stop()).not.toBeNull()
    })

    it('a press by key ends when the focus moves from it to what holds it', async () => {
      await fire(stop()!, key('keydown'))
      await read(a1)
      expect(stop()).not.toBeNull()
      await fire(stop()!, toHolder())
      expect(stop()).toBeNull()
    })

    it.each([
      ['let go first', [1, 37], 7],
      ['let go last', [37, 1], 8],
    ])('two pointers on it: the first, %s, stops the turn it was pressed on', async (_, order, first) => {
      await fire(stop()!, pointer('pointerdown', 1))
      await read({ ...working, turn: 8 })
      await fire(stop()!, pointer('pointerdown', 37))
      for (const id of order) {
        await fire(stop()!, pointer('pointerup', id))
        await click()
      }
      expect(svc.stops.map(s => (s[1] as { turn: number }).turn)).toEqual([first, first === 7 ? 8 : 7])
    })

    it('a second pointer that goes down elsewhere leaves the first its turn', async () => {
      await fire(stop()!, pointer('pointerdown', 1))
      await read({ ...working, turn: 8 })
      await fire(document.body, pointer('pointerdown', 37))
      await fire(stop()!, pointer('pointerup', 1))
      await click()
      expect(svc.stops).toEqual([['a1', { generation: 2, turn: 7 }]])
    })

    it('of two pointers one is cancelled: its click does nothing, the other stops its own turn', async () => {
      await fire(stop()!, pointer('pointerdown', 1))
      await read({ ...working, turn: 8 })
      await fire(stop()!, pointer('pointerdown', 37))
      await fire(stop()!, pointer('pointercancel', 1))
      await click()
      expect(svc.stops).toEqual([])
      await fire(stop()!, pointer('pointerup', 37))
      await click()
      expect(svc.stops).toEqual([['a1', { generation: 2, turn: 8 }]])
    })

    it.each([
      ['Space', ' '],
      ['a pointer', null],
    ])('%s down on it while its write is on its way starts nothing, though the write ends before the release', async (_, held) => {
      let refuse!: () => void
      svc.wait = new Promise(ok => (refuse = () => ok()))
      await act(async () => stop()!.focus())
      await act(async () => stop()!.click())
      expect(svc.stops).toHaveLength(1)
      await fire(stop()!, held ? key('keydown', held) : pointer('pointerdown'))
      await act(async () => refuse())
      expect(stop()!.hasAttribute('aria-disabled')).toBe(false)
      if (held) {
        const up = new KeyboardEvent('keyup', { key: held, bubbles: true, cancelable: true })
        await fire(stop()!, up)
        // The browser clicks at Space's release unless it is told not to.
        expect(up.defaultPrevented).toBe(true)
      } else {
        await fire(stop()!, pointer('pointerup'))
        await click()
      }
      expect(svc.stops).toHaveLength(1)
    })

    it('kept for the focus alone, its row idle: no new press and no other activation does it', async () => {
      await act(async () => stop()!.focus())
      await read(a1)
      expect(document.activeElement).toBe(stop())
      const enter = new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true })
      await fire(stop()!, enter)
      expect(enter.defaultPrevented).toBe(true)
      await fire(stop()!, pointer('pointerdown'))
      await fire(stop()!, pointer('pointerup'))
      await click()
      await act(async () => stop()!.click())
      expect(svc.stops).toEqual([])
      expect(document.activeElement).toBe(stop())
    })

    it('Space down on it before its row went idle still stops the turn that was pressed', async () => {
      await act(async () => stop()!.focus())
      await fire(stop()!, key('keydown'))
      await read({ ...a1, turn: 8 })
      const up = new KeyboardEvent('keyup', { key: ' ', bubbles: true, cancelable: true })
      await fire(stop()!, up)
      expect(up.defaultPrevented).toBe(false)
      await act(async () => stop()!.click())
      expect(svc.stops).toEqual([['a1', { generation: 2, turn: 7 }]])
    })

    describe('a click that names its pointer (Pointer Events 4.2.12.1)', () => {
      const clickOf = (id: number, pointerType = 'touch') => fire(line().querySelector('[data-place="stop"]')!, new PointerEvent('click', { bubbles: true, detail: 1, pointerId: id, pointerType }))
      const turns = () => svc.stops.map(s => (s[1] as { turn: number }).turn)
      const later = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms) })

      it('of a pointer that went down while the write was on its way takes no other press', async () => {
        let refuse!: () => void
        svc.wait = new Promise(ok => (refuse = () => ok()))
        await act(async () => stop()!.click())
        await fire(stop()!, pointer('pointerdown', 1))
        await act(async () => refuse())
        await read({ ...working, turn: 8 })
        svc.stops = []
        await fire(stop()!, pointer('pointerdown', 37))
        await fire(stop()!, pointer('pointerup', 37))
        await fire(stop()!, pointer('pointerup', 1))
        await clickOf(1)
        expect(turns()).toEqual([])
        await clickOf(37)
        expect(turns()).toEqual([8])
      })

      it('of a cancelled pointer takes no other press', async () => {
        await fire(stop()!, pointer('pointerdown', 1))
        await fire(stop()!, pointer('pointercancel', 1))
        await fire(stop()!, pointer('pointerdown', 37))
        await fire(stop()!, pointer('pointerup', 37))
        await clickOf(1)
        expect(turns()).toEqual([])
        await clickOf(37)
        expect(turns()).toEqual([7])
      })

      it('of two that wait for theirs, each ends its own, in whatever order they come and some time later', async () => {
        await fire(stop()!, pointer('pointerdown', 1))
        await read({ ...working, turn: 8 })
        await fire(stop()!, pointer('pointerdown', 37))
        await fire(stop()!, pointer('pointerup', 1))
        await fire(stop()!, pointer('pointerup', 37))
        await later(300)
        await clickOf(37)
        await clickOf(1)
        expect(turns()).toEqual([8, 7])
      })

      it('a release that no click follows ends: the button does not stay for it', async () => {
        await fire(stop()!, pointer('pointerdown', 1))
        await read(a1)
        await fire(stop()!, pointer('pointerup', 1))
        await later(300)
        expect(stop()).not.toBeNull()
        await later(1000)
        expect(stop()).toBeNull()
      })

      it('one that says it is no pointer acts whatever its count; one of a pointer that pressed nothing here does not', async () => {
        await clickOf(5, 'mouse')
        expect(turns()).toEqual([])
        await clickOf(-1, '')
        expect(turns()).toEqual([7])
      })
    })

    it.each([
      ['en', 'Not available now: what it acts on has changed.'],
      ['zh-CN', '现在不能用：它针对的内容已经变了。'],
      ['ja', '今は使えません：対象の状態が変わりました。'],
    ])('kept for the focus alone it says why, instead of its hint, and is offered again as before (%s)', async (lang, why) => {
      const previous = i18n.language
      try {
        await act(async () => void (await i18n.changeLanguage(lang)))
        const waits = { held: null, waiting: 2 }
        await read({ ...working, waits })
        await act(async () => stop()!.focus())
        const node = stop()
        const hint = () => document.getElementById(node!.getAttribute('aria-describedby') ?? '')?.textContent ?? null
        expect(hint()).not.toBeNull()
        expect(node!.hasAttribute('data-unavailable')).toBe(false)
        await read({ ...a1, waits })
        expect(stop()).toBe(node)
        expect(node!.hasAttribute('data-unavailable')).toBe(true)
        expect(hint()).toBe(why)
        await read({ ...working, turn: 8 })
        expect(node!.hasAttribute('data-unavailable')).toBe(false)
        expect(hint()).toBeNull()
        // With no hint open before, it says why too.
        await read(a1)
        expect(hint()).toBe(why)
      } finally {
        await act(async () => void (await i18n.changeLanguage(previous)))
      }
    })

    it('held down, no longer offered, it is not said to be unavailable: its release still does it', async () => {
      await act(async () => stop()!.focus())
      await fire(stop()!, key('keydown'))
      await read(a1)
      expect(stop()!.hasAttribute('data-unavailable')).toBe(false)
      expect(stop()!.hasAttribute('aria-disabled')).toBe(false)
    })

    it('Space let go on it, pressed elsewhere, is no press of it', async () => {
      const up = new KeyboardEvent('keyup', { key: ' ', bubbles: true, cancelable: true })
      await fire(stop()!, up)
      expect(up.defaultPrevented).toBe(true)
      await fire(stop()!, key('keydown'))
      const own = new KeyboardEvent('keyup', { key: ' ', bubbles: true, cancelable: true })
      await fire(stop()!, own)
      expect(own.defaultPrevented).toBe(false)
    })

    it('Enter held down is one press', async () => {
      await fire(stop()!, key('keydown', 'Enter'))
      const again = new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true, repeat: true })
      await fire(stop()!, again)
      expect(again.defaultPrevented).toBe(true)
    })

    it('while the write is on its way it does nothing more, and keeps the focus', async () => {
      let refuse!: () => void
      svc.wait = new Promise(ok => (refuse = () => ok()))
      await act(async () => stop()!.focus())
      await act(async () => stop()!.click())
      expect(stop()!.getAttribute('aria-disabled')).toBe('true')
      await act(async () => stop()!.click())
      expect(svc.stops).toHaveLength(1)
      await act(async () => refuse())
      expect(stop()!.hasAttribute('aria-disabled')).toBe(false)
      expect(document.activeElement).toBe(stop())
    })
  })

  it('an agent that closes, and one that comes, change no row until the list is redrawn', async () => {
    const other = { ...a1, id: 'a2', name: 'worker-4' }
    const ids = (of: string) => [...host.querySelectorAll(`[data-${of}] > li`)].map(l => l.getAttribute('data-agent'))
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    svc.live = [a1, other]
    await view()
    await act(async () => host.querySelector<HTMLButtonElement>('[data-closed-fold]')!.click())
    const redraw = () => host.querySelector<HTMLButtonElement>('[data-act="redraw"]')
    expect(redraw()).toBeNull()
    named = [{ ...a1, state: 'closed', closed_generation: 2, situation: { row: 'closed', by: { kind: 'user' } } }]
    svc.live = [{ ...a1, id: 'a0', name: 'worker-1' }, other]
    await act(async () => { await vi.runOnlyPendingTimersAsync() })
    await act(async () => live.notice({ kinds: ['agents'] }))
    await view()
    expect(ids('live')).toEqual(['a1', 'a2'])
    expect(host.querySelector('li[data-agent="a1"] [data-says]')!.textContent).toBe('closed by you')
    // One comes, one changes its group.
    expect(redraw()!.textContent).toBe('list changed (2): redraw')
    expect(host.querySelector('[data-closed-fold]')!.textContent).toBe('closed (0)')
    await act(async () => redraw()!.click())
    expect(ids('live')).toEqual(['a0', 'a2'])
    expect(ids('closed')).toEqual(['a1'])
    expect(redraw()).toBeNull()
    expect(document.activeElement).toBe(host.querySelector('[data-agents] > section'))
    named = []
    vi.useRealTimers()
  })

  describe('the two reads of the agents for a moment do not agree', () => {
    const ids = (of: string) => [...host.querySelectorAll(`[data-${of}] > li`)].map(l => l.getAttribute('data-agent'))
    const shut = { ...a1, state: 'closed', closed_generation: 2, situation: { row: 'closed', by: { kind: 'user' } } } as Agent
    const again = { ...a1, state: 'starting', generation: 3, situation: { row: 'starting' } } as Agent
    const other = { ...a1, id: 'a2', name: 'worker-4' }
    const redraw = () => host.querySelector<HTMLButtonElement>('[data-act="redraw"]')
    /** The names' read, then the intent's, or the other way round. */
    const answers = {
      names: async (now: Agent[]) => {
        named = now
        await view()
      },
      live: async (now: object[]) => {
        svc.live = now
        await act(async () => { await vi.runOnlyPendingTimersAsync() })
        await act(async () => live.notice({ kinds: ['agents'] }))
      },
    }
    beforeEach(() => void vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] }))
    afterEach(() => {
      named = []
      vi.useRealTimers()
    })
    const start = async (first: Agent) => {
      named = [first, other]
      svc.live = first.state === 'closed' ? [other] : [first, other]
      await view()
      await act(async () => host.querySelector<HTMLButtonElement>('[data-closed-fold]')!.click())
    }

    it.each(['names', 'live'] as const)('at a close, the %s first: redrawn between them, and after, the agent is in one group', async first => {
      await start(a1 as Agent)
      const now = { names: () => answers.names([shut, other]), live: () => answers.live([other]) }
      await now[first]()
      if (redraw()) await act(async () => redraw()!.click())
      expect([...ids('live'), ...ids('closed')].sort()).toEqual(['a1', 'a2'])
      await now[first === 'names' ? 'live' : 'names']()
      if (redraw()) await act(async () => redraw()!.click())
      expect([ids('live'), ids('closed')]).toEqual([['a2'], ['a1']])
      expect(redraw()).toBeNull()
    })

    it.each(['names', 'live'] as const)('at a restart, the %s first: the same', async first => {
      await start(shut)
      expect([ids('live'), ids('closed')]).toEqual([['a2'], ['a1']])
      const now = { names: () => answers.names([again, other]), live: () => answers.live([again, other]) }
      await now[first]()
      if (redraw()) await act(async () => redraw()!.click())
      expect([...ids('live'), ...ids('closed')].sort()).toEqual(['a1', 'a2'])
      await now[first === 'names' ? 'live' : 'names']()
      if (redraw()) await act(async () => redraw()!.click())
      expect([ids('live'), ids('closed')]).toEqual([['a1', 'a2'], []])
      expect(redraw()).toBeNull()
    })

    describe("and the names' own two reads straddle a close", () => {
      const names = async () => answers.names([...(await readAgents('p', 'i')).values()])
      const lead = { ...a1, id: 'm', name: 'manager', role: 'manager', intent: null }
      const draw = async () => {
        if (redraw()) await act(async () => redraw()!.click())
      }
      afterEach(() => {
        svc.project = null
        svc.closed = []
      })

      it('the live one from before it, the closed one from after it: the close counts', async () => {
        await start(a1 as Agent)
        svc.project = [lead, a1, other]
        svc.closed = [shut]
        await answers.live([other])
        await names()
        await draw()
        expect([ids('live'), ids('closed')]).toEqual([['a2'], ['a1']])
        expect(redraw()).toBeNull()
      })

      it('the live one from after it, the closed one from before it: the agent stays where it is until it is read again', async () => {
        await start(a1 as Agent)
        svc.project = [lead, other]
        svc.closed = []
        await answers.live([other])
        await names()
        await draw()
        expect([ids('live'), ids('closed')]).toEqual([['a1', 'a2'], []])
        svc.closed = [shut]
        await names()
        await draw()
        expect([ids('live'), ids('closed')]).toEqual([['a2'], ['a1']])
      })

      it('a start after the close counts over it', async () => {
        svc.project = [lead, again, other]
        svc.closed = [shut]
        expect((await readAgents('p', 'i')).get('a1')).toBe(again)
      })
    })

    it('opened between the two answers, the agent is drawn once', async () => {
      named = [shut, other]
      svc.live = [a1, other]
      await view()
      await act(async () => host.querySelector<HTMLButtonElement>('[data-closed-fold]')!.click())
      expect([...ids('live'), ...ids('closed')].sort()).toEqual(['a1', 'a2'])
    })
  })

  it('with its output open, what changed is said in words, and a clock that moves on says nothing', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'Date'], now: 1_700_000_600_000 })
    const read = async (agent: object) => {
      svc.live = [agent]
      await act(async () => { await vi.advanceTimersByTimeAsync(2000) })
      await act(async () => live.notice({ kinds: ['agents'] }))
    }
    const told = () => host.querySelector('[data-announce]')!.textContent
    const id = 'message-of-the-service'
    svc.live = [a1]
    await view()
    await read({ ...a1, waits: { held: { message: id, since: new Date(1_700_000_000_000).toISOString() }, waiting: 0 } })
    expect(host.querySelector('li [data-whole]')!.textContent).toContain('held at an unconfirmed message')
    expect(told()).toContain('held at an unconfirmed message')
    expect(told()).not.toContain(id)
    const before = told()
    const line = host.querySelector('li [data-whole]')!.textContent
    await act(async () => { await vi.advanceTimersByTimeAsync(180_000) })
    expect(host.querySelector('li [data-whole]')!.textContent).not.toBe(line)
    expect(told()).toBe(before)
    vi.useRealTimers()
  })

  it('commands an idle agent runs in the background: the line and its details say the first by its text, and the live region only how many', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    const read = async (background?: Agent['background']) => {
      svc.live = [{ ...a1, background }]
      await act(async () => { await vi.advanceTimersByTimeAsync(2000) })
      await act(async () => live.notice({ kinds: ['agents'] }))
    }
    const part = (name: string) => host.querySelector(`li [data-${name}]`)!.textContent
    const told = () => host.querySelector('[data-announce]')!.textContent
    svc.live = [a1]
    await view()
    await read({ text: 'Wait five seconds', count: 1 })
    expect(part('says')).toMatch(/^idle since .* · background command running: “\u2068Wait five seconds\u2069”$/)
    expect(part('whole')).toBe(part('says'))
    expect(told()).toMatch(/^worker-3: idle since .* · background command running$/)
    // Another text alone is no news; another number is.
    const region = host.querySelector('[data-announce] span')
    await read({ text: 'Build the page', count: 1 })
    expect(part('says')).toContain('Build the page')
    expect(host.querySelector('[data-announce] span'), 'nothing more was said').toBe(region)
    await read({ text: 'Build the page', count: 2 })
    expect(told()).toMatch(/^worker-3: idle since .* · 2 background commands running$/)
    await read()
    expect(told()).toMatch(/^worker-3: idle since [^·]*$/)
    vi.useRealTimers()
  })

  it('a reason with a direction control is still shown with it, in the line and its details', async () => {
    svc.live = [{ ...a1, state: 'stopped', situation: { row: 'stopped' }, start_error: { kind: 'reported', text: 'exit \u202e1' } }]
    await view()
    for (const part of ['says', 'whole']) expect(host.querySelector(`li [data-${part}]`)!.textContent).toContain('stopped: the program reported: exit ⟨U+202E⟩1')
  })

  it('a name that puts the agents in another order says so without a number', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    svc.live = [a1, { ...a1, id: 'a2', name: 'worker-4' }]
    await view()
    svc.live = [a1, { ...a1, id: 'a2', name: 'worker-1' }]
    await act(async () => { await vi.runOnlyPendingTimersAsync() })
    await act(async () => live.notice({ kinds: ['agents'] }))
    expect(host.querySelector('[data-act="redraw"]')!.textContent).toBe('list changed: redraw')
    vi.useRealTimers()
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
