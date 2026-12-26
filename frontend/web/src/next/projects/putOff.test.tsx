// The findings put off in a project (page.md 6.1, W37): by intent, the user's picks done together
// or dropped with a reason; what comes or goes while it is open moves no box.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Refused } from '../api/client'
import { Live } from '../api/live'
import { LiveContext } from '../api/useLive'
import type { PutOff as Item } from '../api/calls'
import { PutOff } from './PutOff'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const svc = vi.hoisted(() => ({ items: [] as unknown[], posts: [] as unknown[][], sent: true, went: [] as unknown[], refuse: null as unknown }))
const post = vi.hoisted(() => (name: string) => async (...a: unknown[]) => {
  svc.posts.push([name, ...a])
  if (svc.refuse !== null) throw svc.refuse
  return { items: a[0], sent: svc.sent }
})
vi.mock('../api/calls', () => ({ putOff: async () => ({ items: svc.items }), doTogether: post('together'), dropFindings: post('drop') }))
vi.mock('../app/route', () => ({ go: (a: unknown) => svc.went.push(a) }))

const item = (id: string, no: number, over: object = {}, takes = true): Item => ({
  finding: { id, task: `t${no}`, no: 1, name: 'P2-1', level: 'p2', text: `text ${id}`, impact: 'i', places: [], state: 'deferred', decided_note: null, decided_at: '2026-12-26T10:00:00Z', ...over },
  name: `i${no}#9`, intent: `i-${no}`, of: { id: `i-${no}`, no, title: `intent ${no}`, takes },
}) as unknown as Item

let root: Root, host: HTMLDivElement, live: Live
beforeEach(() => {
  Object.assign(svc, { items: [], posts: [], sent: true, went: [], refuse: null })
  live = new Live({ hidden: () => false }, () => 0)
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})
afterEach(() => { act(() => root.unmount()); host.remove() })
const draw = async (...items: Item[]) => {
  svc.items = items
  await act(async () => root.render(<LiveContext.Provider value={live}><TooltipProvider><PutOff project="p" /></TooltipProvider></LiveContext.Provider>))
}
const again = async (...items: Item[]) => {
  svc.items = items
  await act(() => new Promise(r => setTimeout(r, 250)))
  await act(async () => live.notice({ kinds: ['work'] }))
  await act(() => new Promise(r => setTimeout(r, 50)))
}
const box = (id: string) => host.querySelector<HTMLInputElement>(`[data-finding="${id}"] input`)!
const button = (name: string) => [...host.querySelectorAll('button')].find(b => b.textContent === name)
const click = (e: HTMLElement) => act(async () => e.click())
const acts = () => host.querySelector('[data-put-off-acts]')
const ids = () => [...host.querySelectorAll('[data-finding]')].map(r => r.getAttribute('data-finding'))

it('nothing put off says so', async () => {
  await draw()
  expect(host.textContent).toContain('Nothing deferred here.')
})

it('by intent, each with its review, its note and whether it is scheduled; its text leads to it there', async () => {
  await draw(item('a', 1, { decided_note: 'later \u202Eon' }), item('b', 2), item('c', 1, { state: 'scheduled' }))
  expect([...host.querySelectorAll('h3')].map(h => h.textContent)).toEqual(['i1 intent 1', 'i2 intent 2'])
  expect(ids()).toEqual(['a', 'c', 'b'])
  expect(host.querySelector('[data-finding="a"]')!.textContent).toContain('i1#9 P2-1')
  expect(host.textContent).toContain('later ')
  expect(host.textContent).not.toContain('\u202E')
  expect(host.querySelector('[data-finding="c"]')!.textContent).toContain('scheduled')
  await click(button('text b')!)
  expect(svc.went).toEqual([{ kind: 'intent', project: 'p', intent: 'i-2', task: 't2', finding: 'b' }])
})

it('several of one intent are done together, and it says to whom they went', async () => {
  await draw(item('a', 1), item('b', 1))
  expect(acts()).toBeNull()
  await click(box('a')); await click(box('b'))
  expect(acts()!.textContent).toContain('2 selected')
  await click(button('Do together')!)
  expect(svc.posts).toEqual([['together', ['a', 'b']]])
  expect(acts()).toBeNull()
  expect(host.querySelector('[role="status"]')!.textContent).toBe("Sent to i1's teamlead as one message.")
})

it('all scheduled since, apart: it does not say they were sent', async () => {
  svc.sent = false
  await draw(item('a', 1), item('b', 1))
  await click(box('a')); await click(box('b'))
  await click(button('Do together')!)
  expect(host.querySelector('[role="status"]')!.textContent).toBe('i1: these were scheduled already; nothing was sent now.')
})

it.each([
  ['of two intents', [item('a', 1), item('b', 2)], 'Pick findings of one intent.'],
  ['scheduled already', [item('a', 1), item('b', 1, { state: 'scheduled' })], 'What is scheduled already can only be dropped.'],
  ['of an intent not under way', [item('a', 1, {}, false)], 'i1 is not under way: its findings can only be dropped.'],
] as const)('%s: not done together, and why; dropped with a reason', async (_, items, why) => {
  await draw(...items)
  for (const i of items) await click(box(i.finding.id))
  expect(acts()!.textContent).toContain(why)
  expect(button('Do together')!.disabled).toBe(true)
  await click(button('Drop')!)
  const reason = acts()!.querySelector('input')!
  expect(button(`Drop ${items.length}`)!.disabled).toBe(true)
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(reason, ' obsolete ')
    reason.dispatchEvent(new Event('input', { bubbles: true }))
  })
  await click(button(`Drop ${items.length}`)!)
  expect(svc.posts).toEqual([['drop', items.map(i => i.finding.id), 'obsolete']])
  await again()
  expect(ids()).toEqual([])
})

it('refused: why, and what was picked is still picked', async () => {
  await draw(item('a', 1))
  svc.refuse = new Refused(422, { code: 'x', message: 'It is not deferred', params: {} } as never)
  await click(box('a'))
  await click(button('Do together')!)
  expect(acts()!.querySelector('[role="alert"]')).not.toBeNull()
  expect(box('a').checked).toBe(true)
})

it('what comes waits behind a line, what goes stays, is no longer picked and says so', async () => {
  await draw(item('a', 1), item('b', 1))
  await click(box('a')); await click(box('b'))
  await again(item('z', 1, { level: 'p1' }), item('b', 1))
  expect(ids()).toEqual(['a', 'b'])
  expect([box('a').disabled, box('a').checked, box('b').checked]).toEqual([true, false, true])
  expect(host.querySelector('[data-finding="a"]')!.textContent).toContain('no longer put off')
  expect(acts()!.textContent).toContain('1 selected')
  await click(button('1 new')!)
  expect(ids()).toEqual(['z', 'b'])
  expect(box('b').checked).toBe(true)
})
