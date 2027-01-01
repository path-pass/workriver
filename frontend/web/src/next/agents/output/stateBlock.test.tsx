// The state block at the head of an agent's output (page.md 5.3): the link keeps its message
// until the user takes the new one; everything the line cuts is here whole.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Refused, Superseded } from '../../api/client'
import type { Agent } from '../../api/wire'
import { details } from '../../app/frames'
import { Acted } from '../acted'
import { StateBlock } from './StateBlock'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const agent = (held: string | null, more: Partial<Agent> = {}): Agent => ({
  id: 'a1', machine: 'm', project: 'p', intent: 'i', role: 'worker', name: 'worker-3', harness: 'codex', model: null, generation: 2, turn: 7,
  state: 'working', state_since_ms: 1000, unusable_reason: null, unusable_since_ms: null, started_by: { kind: 'user' }, start_error: null,
  runs_model: null, runs_version: null, closed_generation: null, blind: null, start_again: false, situation: { row: 'working' },
  waits: { held: held === null ? null : { message: held, since: new Date(Date.now() - 360_000).toISOString() }, waiting: 2 }, ...more,
})

let root: Root, host: HTMLDivElement
let opened: string[]
let refusal: Error | null
let hanging: Promise<void> | undefined
const acted = new Acted(() => {})
beforeEach(() => {
  opened = []
  refusal = null
  hanging = undefined
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})
const open = async (m: string) => {
  if (refusal) throw refusal
  opened.push(m)
  await hanging
}
const draw = (a: Agent) =>
  act(() =>
    root.render(
      <TooltipProvider>
        <div data-agents="">
          <ul><li data-agent="a1"><button type="button" data-pick="" /></li></ul>
          <StateBlock agent={a} intentNo={1} tasks={[]} nameOf={x => x} acted={acted} onMessage={open} />
        </div>
      </TooltipProvider>,
    ),
  )
const control = (name: string) => host.querySelector<HTMLButtonElement>(`[data-act="${name}"]`)
const facts = () => host.querySelector<HTMLElement>('[data-facts]')!

it('the link opens the message it was drawn with; the new one, or none, comes by "redraw"', async () => {
  draw(agent(null))
  expect(control('heldLink')).toBeNull()
  draw(agent('m7'))
  draw(agent('m8'))
  await act(async () => control('heldLink')!.click())
  expect(opened).toEqual(['m7'])
  act(() => control('redrawLink')!.click())
  expect(control('redrawLink')).toBeNull()
  await act(async () => control('heldLink')!.click())
  expect(opened).toEqual(['m7', 'm8'])
  draw(agent(null))
  await act(async () => control('heldLink')!.click())
  expect(opened).toEqual(['m7', 'm8', 'm8'])
  act(() => control('redrawLink')!.click())
  act(() => facts().focus())
  expect(control('heldLink')).toBeNull()
})

it('says every fact whole; Escape in it gives the focus back to the name', () => {
  acted.refuse(new Superseded())
  draw(agent('m7', { file_refusal: 'older', leftovers: 2 }))
  for (const said of ['working, turn 7', 'not done: nothing was sent', 'may be stuck: stop its turn or close it', 'held at an unconfirmed message for 6m', "this agent's file is older", '2 processes of its previous run', '2 waiting']) expect(facts().textContent).toContain(said)
  act(() => facts().focus())
  act(() => void facts().dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })))
  expect(document.activeElement).toBe(host.querySelector('[data-pick]'))
})

it('a held message that cannot be opened: the reason is first among the facts, until one is asked for again', async () => {
  draw(agent('m7'))
  refusal = new Refused(404, { kind: 'missing', code: 'chat.not_found', params: {}, message: 'no such message' })
  await act(async () => control('heldLink')!.click())
  const said = facts().querySelector('[role="alert"]')!
  expect(facts().firstElementChild).toBe(said)
  expect(said.textContent).not.toBe('')
  expect([...host.querySelectorAll('button')].some(b => b.textContent === 'Copy details')).toBe(true)
  refusal = null
  await act(async () => control('heldLink')!.click())
  expect(facts().querySelector('[role="alert"]')).toBeNull()
  expect(opened).toEqual(['m7'])
})

it('the link opens the one it is drawn with now, also while the one before is still being read', async () => {
  draw(agent('m7'))
  hanging = new Promise(() => {})
  await act(async () => control('heldLink')!.click())
  draw(agent('m8'))
  act(() => control('redrawLink')!.click())
  await act(async () => control('heldLink')!.click())
  expect(opened).toEqual(['m7', 'm8'])
})

it('"copy details" copies those of every refusal shown, in their order: the message\'s, the act\'s, or both', async () => {
  const copied: string[] = []
  vi.stubGlobal('navigator', { ...navigator, clipboard: { writeText: async (x: string) => void copied.push(x) } })
  try {
    const copy = () => act(async () => [...host.querySelectorAll('button')].find(b => /^(Copy details|Copied)/.test(b.textContent!))!.click())
    const no = (code: string) => new Refused(409, { kind: 'conflict', code, params: {}, message: code })
    const message = no('chat.not_found'), stop = no('agents.not_running')
    acted.refuse(stop)
    draw(agent('m7'))
    await copy()
    refusal = message
    await act(async () => control('heldLink')!.click())
    await copy()
    act(() => acted.clear())
    draw(agent('m7'))
    await copy()
    expect(copied).toEqual([details(stop), `${details(message)}\n${details(stop)}`, details(message)])
  } finally {
    acted.clear()
    vi.unstubAllGlobals()
  }
})
