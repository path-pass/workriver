// An act with a confirmation is about one start (page.md 5.3, 10): what the user saw when the
// confirmation opened is what is submitted, whatever the line shows by the time it is confirmed.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import type { Agent } from '../api/wire'
import { LineActs } from './acts'
import type { Act } from './line'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const sent = vi.hoisted(() => ({ close: [] as unknown[][] }))
vi.mock('../api/calls', () => ({
  closeAgent: async (...args: unknown[]) => {
    sent.close.push(args)
    return {}
  },
}))

const agent = (generation: number): Agent => ({
  id: 'a1', machine: 'm', project: 'p', intent: 'i', role: 'worker', name: 'worker-3', harness: 'codex', model: null, generation, turn: 7,
  state: 'idle', state_since_ms: 1000, unusable_reason: null, unusable_since_ms: null, started_by: { kind: 'user' }, start_error: null,
  runs_model: null, runs_version: null, closed_generation: null, blind: null, start_again: false, situation: { row: 'idle' },
})

let root: Root, host: HTMLDivElement
beforeEach(() => {
  sent.close = []
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

/** No write of the line. */
const none = { waiting: 0, busy: false, onStop: () => {}, onStartAgain: () => {}, onClosing: () => {}, onProcesses: () => {} }
const button = (text: string) => [...document.querySelectorAll('button')].find(b => b.textContent === text)!

describe('close asks once, about the start it was opened on', () => {
  it('submits the id and start number taken when the dialog opened, though the line moved on to the next start', async () => {
    act(() => root.render(<TooltipProvider><LineActs agent={agent(4)} {...none} acts={['close']} /></TooltipProvider>))
    act(() => host.querySelector<HTMLButtonElement>('[data-act="close"]')!.click())
    act(() => root.render(<TooltipProvider><LineActs agent={agent(5)} {...none} acts={['close']} /></TooltipProvider>))
    expect(document.querySelector('[role="dialog"] [data-start]')!.textContent).toBe('start 4')
    await act(async () => button('Close it').click())
    expect(sent.close).toEqual([['a1', { generation: 4 }]])
  })
})

describe('the stop button', () => {
  it('is one element with and without its hint, so a press begun on it ends on it', () => {
    const draw = (waiting: number) =>
      act(() => root.render(<TooltipProvider><LineActs agent={agent(4)} {...none} waiting={waiting} acts={['stop', 'close']} /></TooltipProvider>))
    draw(1)
    const stop = host.querySelector('[data-act="stop"]')
    draw(0)
    expect(host.querySelector('[data-act="stop"]')).toBe(stop)
    draw(1)
    expect(host.querySelector('[data-act="stop"]')).toBe(stop)
  })

  it('names its hint only while there is one', () => {
    const draw = (waiting: number) =>
      act(() => root.render(<TooltipProvider><LineActs agent={agent(4)} {...none} waiting={waiting} acts={['stop']} /></TooltipProvider>))
    const stop = () => host.querySelector<HTMLButtonElement>('[data-act="stop"]')!
    const hint = () => stop().getAttribute('aria-describedby')
    draw(0)
    act(() => stop().focus())
    expect(hint()).toBeNull()
    act(() => stop().blur())
    draw(1)
    act(() => stop().focus())
    expect(document.getElementById(hint()!)).not.toBeNull()
    draw(0)
    expect(hint()).toBeNull()
    // It is not brought up again by itself.
    act(() => stop().blur())
    draw(1)
    expect(hint()).toBeNull()
  })
})

describe("each act's place", () => {
  const place = (name: string) => host.querySelector<HTMLElement>(`[data-place="${name}"]`)!
  const draw = (...acts: Act[]) => act(() => root.render(<TooltipProvider><LineActs agent={agent(4)} {...none} acts={acts} /></TooltipProvider>))
  const drawn = () => [...host.querySelectorAll('[data-place]')].filter(e => !e.classList.contains('invisible')).map(e => e.getAttribute('data-place'))

  it('all four are laid out in one order whatever the state offers; one not offered is not drawn', () => {
    const order = ['close', 'stop', 'startAgain', 'endProcesses']
    draw('stop', 'close')
    expect([...host.querySelectorAll('[data-place]')].map(e => e.getAttribute('data-place'))).toEqual(order)
    expect(drawn()).toEqual(['close', 'stop'])
    draw('startAgain')
    expect([...host.querySelectorAll('[data-place]')].map(e => e.getAttribute('data-place'))).toEqual(order)
    expect(drawn()).toEqual(['startAgain'])
  })

  it('an act that has the focus stays drawn, no longer offered, until the focus leaves', () => {
    draw('stop', 'close')
    act(() => place('stop').focus())
    draw('close')
    expect(drawn()).toEqual(['close', 'stop'])
    act(() => place('stop').blur())
    expect(drawn()).toEqual(['close'])
  })
})
