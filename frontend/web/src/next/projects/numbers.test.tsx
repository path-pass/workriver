// The left column's numbers (page.md 4, 14.1), drawn from the answers the service gave in its
// own test of them (__fixtures__/numbers.json, from tests/entry.rs
// `the_left_columns_numbers_are_the_needs_counted`): each project's needs-you number and how
// many of its intents are under way; in a project, each intent's number, the other projects'
// sum and how many ended; the machines whose sign-in expired. A zero is drawn as nothing.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { VirtuosoMockContext } from 'react-virtuoso'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import i18n from 'i18next'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Live } from '../api/live'
import type { Machines, ProjectList, ProjectOne, Sidebar } from '../api/wire'
import { LiveContext } from '../api/useLive'
import { Column } from './Column'
import { Footer } from './Footer'
import fx from './__fixtures__/numbers.json'
import { SharedProjects } from './shared'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const answers = fx as unknown as {
  projects: ProjectList
  sidebar: Sidebar
  project: ProjectOne
  machines: Machines
}

vi.mock('../api/calls', () => ({
  project: async () => answers.project,
  sidebar: async () => answers.sidebar,
  machines: async () => answers.machines,
}))
vi.mock('../app/route', () => ({ go: () => {} }))

let host: HTMLDivElement, root: Root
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
const draw = (level: string | null) =>
  act(async () =>
    root.render(
      <LiveContext.Provider value={live}>
        <TooltipProvider>
          <VirtuosoMockContext.Provider value={{ viewportHeight: 600, itemHeight: 40 }}>
            <SharedProjects.Provider value={{ data: answers.projects, error: undefined, retry: () => {} }}>
              <Column level={level} setLevel={() => {}} address={{ kind: 'home' }} goTo={() => {}} />
            </SharedProjects.Provider>
          </VirtuosoMockContext.Provider>
        </TooltipProvider>
      </LiveContext.Provider>,
    ),
  )

const text = (el: Element | null | undefined) => el?.textContent?.replace(/\s+/g, ' ').trim()

it("level one: each project's needs-you number and its intents under way, as the answer has them", async () => {
  await draw(null)
  const [one, other] = answers.projects.items
  expect(one!.needs).toBeGreaterThan(0)
  const row = host.querySelector(`[data-project="${one!.title}"]`)!
  expect(text(row.querySelector('[data-need]'))).toBe(String(one!.needs))
  expect(text(row)).toContain(`${one!.under_way}`)
  // A project nothing waits in has no number.
  expect(other!.needs).toBe(0)
  expect(host.querySelector(`[data-project="${other!.title}"] [data-need]`)).toBeNull()
  // The machines whose sign-in expired, in the footer.
  expect(answers.projects.signed_out_machines).toBe(1)
  expect(text(host.querySelector('[data-trouble]'))).toContain('1')
})

it('the footer says one kind of trouble in its own words, two kinds in one number, and never connected only without any', async () => {
  const none = { signed_out_machines: 0, cut_off_machines: 0, troubled_machines: 0, unconnected_machines: 0 }
  const said = async (n: Partial<typeof none>, lang = 'en') => {
    await act(async () => void (await i18n.changeLanguage(lang)))
    await act(async () => root.render(<TooltipProvider><Footer machinesOpen={false} openMachines={() => {}} openSettings={() => {}} counts={{ ...answers.projects, ...none, ...n }} /></TooltipProvider>))
    const el = host.querySelector('[data-trouble]')
    return el && [text(el), el.classList.contains('text-hold')]
  }
  try {
    expect(await said({})).toBeNull()
    expect(await said({ cut_off_machines: 1, troubled_machines: 1, unconnected_machines: 1 })).toEqual(['· 1 cut off', true])
    expect(await said({ signed_out_machines: 2, troubled_machines: 2 })).toEqual(['· 2 sign-ins expired', true])
    const both = { cut_off_machines: 2, signed_out_machines: 1, troubled_machines: 2, unconnected_machines: 3 }
    expect(await said(both)).toEqual(['· 2 with problems', true])
    expect(await said(both, 'zh-CN')).toEqual(['· 2 台有问题', true])
    expect(await said(both, 'ja')).toEqual(['· 2 台に問題あり', true])
    expect(await said({ unconnected_machines: 1 })).toEqual(['· 1 not connected yet', false])
    expect(await said({ unconnected_machines: 2 }, 'zh-CN')).toEqual(['· 2 台还没连上', false])
  } finally {
    await act(async () => void (await i18n.changeLanguage('en')))
  }
})

it("level two: each intent's number, the other projects' sum and the ended count", async () => {
  const p = answers.projects.items[0]!
  await draw(p.id)
  await act(async () => {})
  for (const i of answers.sidebar.items) {
    const row = host.querySelector(`[data-intent="i${i.no}"]`)
    expect(row, `i${i.no}`).not.toBeNull()
    const need = row!.querySelector('[data-need]')
    if (i.needs > 0) expect(text(need)).toBe(String(i.needs))
    else expect(need).toBeNull()
  }
  expect(answers.sidebar.items.some(i => i.needs > 0)).toBe(true)
  // Nothing waits in the other projects: no sum beside "all projects".
  expect(answers.sidebar.others_need).toBe(0)
  expect(host.querySelector('[data-level="two"] > div:first-child [data-need]')).toBeNull()
  expect(text(host.querySelector('[data-intents] [aria-expanded]'))).toContain(`(${answers.sidebar.ended})`)
})
