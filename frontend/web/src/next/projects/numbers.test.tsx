// The left column's numbers (page.md 4, 14.1), drawn from the answers the service gave in its
// own test of them (__fixtures__/numbers.json, from tests/entry.rs
// `the_left_columns_numbers_are_the_needs_counted`): each project's needs-you number and how
// many of its intents are under way; in a project, each intent's number, the other projects'
// sum and how many ended; the machines whose sign-in expired. A zero is drawn as nothing.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { VirtuosoMockContext } from 'react-virtuoso'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Live } from '../api/live'
import type { Agent, Intent, Machine, Project } from '../api/types'
import { LiveContext } from '../api/useLive'
import { Column } from './Column'
import fx from './__fixtures__/numbers.json'
import { SharedProjects } from './shared'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const answers = fx as unknown as {
  projects: { items: Project[]; signed_out_machines: number }
  sidebar: { items: Intent[]; ended: number; others_need: number }
  project: { project: Project }
  machines: { items: Machine[]; this: string }
  agents: Record<string, Agent[]>
}

vi.mock('../api/calls', () => ({
  liveAgents: async (project: string) => answers.agents[project],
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
  expect(text(host.querySelector('[data-signed-out]'))).toContain('1')
})

it("level two: each intent's number, the other projects' sum and the ended count", async () => {
  const p = answers.projects.items[0]!
  await draw(p.id)
  await act(async () => {})
  for (const i of answers.sidebar.items) {
    const row = host.querySelector(`[data-intent="i${i.no}"]`)
    expect(row, `i${i.no}`).not.toBeNull()
    const need = row!.querySelector('[data-need]')
    if (i.needs! > 0) expect(text(need)).toBe(String(i.needs))
    else expect(need).toBeNull()
  }
  expect(answers.sidebar.items.some(i => i.needs! > 0)).toBe(true)
  // Nothing waits in the other projects: no sum beside "all projects".
  expect(answers.sidebar.others_need).toBe(0)
  expect(host.querySelector('[data-level="two"] > div:first-child [data-need]')).toBeNull()
  expect(text(host.querySelector('[aria-expanded]'))).toContain(`(${answers.sidebar.ended})`)
})
