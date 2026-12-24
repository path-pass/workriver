import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { Live } from '../api/live'
import { LiveContext } from '../api/useLive'
import type { Agent, IntentLine } from '../api/wire'
import { IntentRow, SizeMark } from './IntentRow'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const picked = vi.hoisted(() => ({ refuse: (() => {}) as (e: Error) => void, give: (() => {}) as (a: unknown) => void }))
vi.mock('./sources', () => ({ pickedIntent: () => new Promise((yes, no) => ((picked.give = yes), (picked.refuse = no))) }))

describe("an intent's size after its title (page.md 4, decision 130)", () => {
  it('size_is_carried_and_shown: the letter, quiet, in mono, no box and no colour', () => {
    for (const size of ['S', 'M', 'L'] as const) {
      const html = renderToStaticMarkup(<SizeMark size={size} />)
      expect(html).toContain(`data-size="${size}"`)
      expect(html).toContain(`>${size}</span>`)
      expect(html).toContain('font-mono')
      expect(html).toContain('text-[10px]')
      expect(html).toContain('text-rail-ink-2')
      expect(html).not.toMatch(/border|bg-|rounded/)
    }
  })

  it('draws nothing when the intent has no size', () => {
    expect(renderToStaticMarkup(<SizeMark size={null} />)).toBe('')
  })
})

describe("the picked row's menu, open while the row's read is refused", () => {
  it('stays, and the act chosen in it opens its dialog', async () => {
    const intent = { id: 'i', no: 13, project: 'p', title: 'Speed up', goal: 'g', brief: null, size: null, state: 'delegated', machine: null, needs: 0, lead: { harness: 'codex', model: null }, acts: ['edit', 'abandon'], shown: { word: 'under_way' } } as unknown as IntentLine
    const host = document.body.appendChild(document.createElement('div'))
    const root = createRoot(host)
    const button = (name: string) => [...document.querySelectorAll('button')].find(b => b.textContent === name || b.getAttribute('aria-label') === name)!
    await act(async () => root.render(<LiveContext.Provider value={new Live({ hidden: () => false }, () => 0)}><IntentRow intent={intent} machine={undefined} machines={[]} here="m" picked /></LiveContext.Provider>))
    await act(async () => button('Actions of i13').click())
    await act(async () => picked.refuse(new Error('refused')))
    expect(host.querySelector('[role="alert"]')).not.toBeNull()
    await act(async () => button('Edit…').click())
    expect(document.querySelector('[role="dialog"]')!.textContent).toContain('i13')
    // Closed, the menu of a row that could not be read is not offered.
    expect(button('Actions of i13')).toBeUndefined()
    act(() => root.unmount())
    host.remove()
  })
})

describe("the picked row, its team's machine removed", () => {
  it('says the way out where "start again" would be, and nothing on an ordinary close', async () => {
    const intent = { id: 'i', no: 13, project: 'p', title: 'Speed up', goal: 'g', brief: null, size: null, state: 'delegated', machine: 'n', needs: 0, lead: { harness: 'codex', model: null }, acts: ['edit'], shown: { word: 'teamlead_closed', by: { kind: 'user' } } } as unknown as IntentLine
    const lead = { id: 'l', role: 'teamlead', name: 'lead', state: 'closed', start_again: false, situation: { row: 'closed', by: { kind: 'user' } } } as unknown as Agent
    for (const [removed_machine, wanted] of [[null, null], ['north', 'north was removed. Supersede this intent and delegate its successor. Work that hasn’t been pushed stays on north.']] as const) {
      const host = document.body.appendChild(document.createElement('div'))
      const root = createRoot(host)
      await act(async () => root.render(<LiveContext.Provider value={new Live({ hidden: () => false }, () => 0)}><IntentRow intent={intent} machine={undefined} machines={[]} here="m" picked /></LiveContext.Provider>))
      await act(async () => picked.give({ ...lead, removed_machine }))
      expect(host.querySelector('[data-act="start_again"]')).toBeNull()
      expect(host.querySelector('[data-note]')?.textContent ?? null).toBe(wanted)
      act(() => root.unmount())
      host.remove()
    }
  })
})
