import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { editProject } from '../api/calls'
import { Live } from '../api/live'
import { LiveContext } from '../api/useLive'
import type { Harness, Machine, Model, Project } from '../api/wire'
import { ProjectSettings } from './ProjectSettings'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

vi.mock('../api/calls', () => ({ project: async () => ({ repositories: [] }), editProject: vi.fn() }))

const harness = (name: string, installed = true): Harness => ({
  harness: name, installed, path: installed ? `/bin/${name}` : null, version: installed ? '1.0' : null, models: null,
  seen_at_ms: 1, passed_version: null, check_result: null, check_summary: null, checked_at_ms: null, quota_seen_at_ms: null,
})
const machines: Machine[] = [
  { id: 'away', name: 'server', state: 'active', harnesses: [harness('remote')] },
  { id: 'gone', name: 'old', state: 'removed', harnesses: [harness('retired')] },
  { id: 'here', name: 'desk', state: 'active', harnesses: [harness('alpha'), harness('codex'), harness('absent', false)] },
]

let root: ReturnType<typeof createRoot>
afterEach(() => act(() => root.unmount()))

async function settings(manager: Model = { harness: 'codex', model: null }) {
  const project: Project = { id: 'p', title: 'First', state: 'open', manager, lead: { harness: 'alpha', model: null } }
  root = createRoot(document.createElement('div'))
  await act(async () => root.render(
    <LiveContext.Provider value={new Live({ hidden: () => false }, () => 0)}>
      <ProjectSettings open project={project} machines={machines} here="here" onOpenChange={() => {}} />
    </LiveContext.Provider>,
  ))
  return document.querySelector('[role="dialog"]')!
}

it.each([
  { role: 'manager', index: 0, names: ['alpha', 'codex'] },
  { role: 'teamlead', index: 1, names: ['alpha', 'codex', 'remote'] },
])('W2 offers installed harnesses on eligible active machines for the $role', async ({ index, names }) => {
  const dialog = await settings()
  const trigger = dialog.querySelectorAll('[role="combobox"]')[index]
  act(() => { trigger.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true })) })
  expect([...document.querySelectorAll('[role="option"]')].map(o => o.textContent)).toEqual(names)
})

it('W2 preserves a remote-only manager and model on a title edit', async () => {
  const manager = { harness: 'remote', model: 'saved' }
  const dialog = await settings(manager)
  expect(dialog.querySelector('[role="combobox"]')!.textContent).toBe('remote')
  const title = dialog.querySelector<HTMLInputElement>('input[required]')!
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(title, 'Renamed')
    title.dispatchEvent(new Event('input', { bubbles: true }))
  })
  await act(async () => dialog.querySelector<HTMLButtonElement>('section button:not([role="combobox"])')!.click())
  expect(editProject).toHaveBeenCalledWith('p', expect.objectContaining({ title: 'Renamed', manager }))
})

it('remove_one_harness keeps the saved value visible without offering it in the picker', async () => {
  const dialog = await settings({ harness: 'absent', model: 'saved' })
  const trigger = dialog.querySelector('[role="combobox"]')!
  expect(trigger.textContent).toBe('absent')
  act(() => { trigger.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true })) })
  expect([...document.querySelectorAll('[role="option"]')].map(o => o.textContent)).toEqual(['alpha', 'codex'])
})
