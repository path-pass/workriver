import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { describe, expect, it, vi } from 'vitest'
import i18n from 'i18next'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { addProject, machines } from '../api/calls'
import { Live, READ_EVERY_MS } from '../api/live'
import { LiveContext } from '../api/useLive'
import type { Harness } from '../api/wire'
import { AddProject } from '../projects/acts'
import { Column } from '../projects/Column'
import { SharedProjects } from '../projects/shared'
import { Middle } from './Middle'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

vi.mock('../api/calls', () => ({ machines: vi.fn(), addProject: vi.fn() }))

const harness = (name: string, installed = true): Harness => ({
  harness: name, installed, path: installed ? `/bin/${name}` : null, version: installed ? '1.0' : null, models: null,
  seen_at_ms: 1, passed_version: null, check_result: null, check_summary: null, checked_at_ms: null, quota_seen_at_ms: null,
})

const disconnected = { version: null, heard_at_ms: 1, connected: false, ever_connected: false }
const fleet = (local: string[] = [], away: string[] = ['claude']) => ({
  this: 'here', socket: '/data/api.sock',
  items: [
    { ...disconnected, id: 'away', name: 'server', state: 'active' as const, sign_in: [], harnesses: away.map(name => harness(name)) },
    { ...disconnected, id: 'gone', name: 'old', state: 'removed' as const, sign_in: [], harnesses: [harness('retired')] },
    { ...disconnected, id: 'here', name: 'desk\u202e', state: 'active' as const, sign_in: [], harnesses: [harness('absent', false), ...local.map(name => harness(name))] },
  ],
})

function type(input: HTMLInputElement, value: string) {
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, value)
    input.dispatchEvent(new Event('input', { bubbles: true }))
  })
}

const choices = (dialog: Element) => [...dialog.querySelectorAll('select')].map(s => [...s.options].map(o => o.value))
const picked = (dialog: Element) => [...dialog.querySelectorAll('[role="combobox"]')].map(b => b.textContent)

describe.each([
  {
    lang: 'en', add: 'Add a project',
    lead: 'A project holds its repositories, its manager and its intents. If you haven’t added a harness yet, open Machines, choose Add harness on the card marked “this machine”, and confirm.',
    missing: 'No harness is available on “desk⟨U+202E⟩”. Open Machines, choose Add harness on its card, and confirm.',
    ready: 'Add starts the project’s manager on “desk⟨U+202E⟩”. Repositories can be added later.',
  },
  {
    lang: 'zh-CN', add: '添加项目',
    lead: '项目包含它的仓库、manager 和 intent。还没有 harness 时，先到「机器」，在标有「本机」的卡片上点「添加 Harness」并确认。',
    missing: '「desk⟨U+202E⟩」上还没有可选的 harness。先到「机器」，在它的卡片上点「添加 Harness」并确认。',
    ready: '点「添加」后，workriver 会在「desk⟨U+202E⟩」上启动项目的 manager。仓库可以稍后再加。',
  },
  {
    lang: 'ja', add: 'プロジェクトを追加',
    lead: 'プロジェクトはリポジトリ、manager、intent をまとめます。harness がまだなければ、先に「マシン」を開き、「このマシン」と表示されたカードで「ハーネスを追加」を選び、確認します。',
    missing: '「desk⟨U+202E⟩」で選べる harness がまだありません。「マシン」を開き、そのマシンのカードで「ハーネスを追加」を選んで確認してください。',
    ready: '「追加」で「desk⟨U+202E⟩」上にプロジェクトの manager が起動します。リポジトリは後から追加できます。',
  },
])('both_project_buttons_explain_missing_harness_and_manager_start ($lang)', ({ lang, add, lead, missing, ready }) => {
  it.each(['home', 'level one'])('%s', async entry => {
    const previous = i18n.language
    const host = document.body.appendChild(document.createElement('div'))
    const root = createRoot(host)
    const live = new Live({ hidden: () => false }, () => 0)
    const data = { items: [], older: null, signed_out_machines: 0 }
    vi.useFakeTimers()
    try {
      await i18n.changeLanguage(lang)
      vi.mocked(machines).mockReset().mockRejectedValueOnce(new Error('read failed')).mockResolvedValueOnce(fleet()).mockResolvedValueOnce(fleet(['codex']))
      vi.mocked(addProject).mockReset().mockRejectedValue(new Error('write refused'))
      act(() => root.render(
        <LiveContext.Provider value={live}>
          <TooltipProvider>
            <SharedProjects.Provider value={{ data, error: undefined, retry: () => {} }}>
              <Column level={null} setLevel={() => {}} address={{ kind: 'home' }} goTo={() => {}} />
              <Middle address={{ kind: 'home' }} />
            </SharedProjects.Provider>
          </TooltipProvider>
        </LiveContext.Provider>,
      ))
      const home = host.querySelector('[data-first-project]')!
      expect(machines).not.toHaveBeenCalled()
      expect.soft(home.textContent).toContain(lead)
      expect.soft(home.textContent).not.toContain('workriver project add')
      const button = entry === 'home' ? home.querySelector('button')! : host.querySelector<HTMLButtonElement>('[data-level="one"] button')!
      expect(button.getAttribute('aria-label') ?? button.textContent).toBe(add)
      act(() => button.click())
      const dialog = document.querySelector('[role="dialog"]')!
      expect(dialog.querySelector('[data-placeholder]')).not.toBeNull()
      expect(dialog.textContent).not.toContain(missing)
      expect(dialog.textContent).not.toContain(ready)
      await act(() => vi.advanceTimersByTimeAsync(READ_EVERY_MS))
      const retry = dialog.querySelector<HTMLButtonElement>('[role="alert"] button')!
      expect(retry).not.toBeNull()
      expect(dialog.textContent).not.toContain(missing)
      expect(dialog.textContent).not.toContain(ready)
      await act(async () => retry.click())
      const description = () => dialog.querySelector('[data-slot="dialog-description"]')!
      expect.soft(description().textContent).toBe(missing)
      expect.soft(description().classList.contains('wrap-anywhere')).toBe(true)
      expect.soft(dialog.textContent).not.toContain(ready)
      type(dialog.querySelector<HTMLInputElement>('input[required]')!, 'First')
      const submit = dialog.querySelector<HTMLButtonElement>('button[type="submit"]')!
      expect.soft(submit.disabled).toBe(true)
      expect.soft(picked(dialog)).toEqual([])
      await act(async () => {
        dialog.querySelector('form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }))
      })
      expect.soft(addProject).not.toHaveBeenCalled()
      live.notice({ kinds: ['agents'] })
      await act(() => vi.advanceTimersByTimeAsync(READ_EVERY_MS))
      expect.soft(description().textContent).toBe(ready)
      expect(dialog.textContent).not.toContain(missing)
      expect(machines).toHaveBeenCalledTimes(3)
      expect.soft(choices(dialog)).toEqual([['codex'], ['claude', 'codex']])
      expect.soft(picked(dialog)).toEqual(['codex', 'codex'])
      expect(submit.disabled).toBe(false)
    } finally {
      act(() => root.unmount())
      host.remove()
      vi.useRealTimers()
      await i18n.changeLanguage(previous)
    }
  })
})

it('refresh keeps valid choices and clears each model when its harness is no longer offered', async () => {
  const host = document.body.appendChild(document.createElement('div'))
  const root = createRoot(host)
  const live = new Live({ hidden: () => false }, () => 0)
  const refresh = async (local: string[] = [], away?: string[]) => {
    vi.mocked(machines).mockResolvedValueOnce(fleet(local, away))
    live.notice({ kinds: ['agents'] })
    await act(() => vi.advanceTimersByTimeAsync(READ_EVERY_MS))
  }
  vi.useFakeTimers()
  try {
    vi.mocked(machines).mockReset().mockResolvedValueOnce(fleet(['alpha', 'claude', 'codex']))
    vi.mocked(addProject).mockReset().mockRejectedValue(new Error('write refused'))
    await act(async () => root.render(
      <LiveContext.Provider value={live}>
        <AddProject open onOpenChange={() => {}} />
      </LiveContext.Provider>,
    ))
    const dialog = document.querySelector('[role="dialog"]')!
    type(dialog.querySelector<HTMLInputElement>('input[required]')!, 'First')
    for (const select of dialog.querySelectorAll('select')) {
      act(() => {
        select.value = 'claude'
        select.dispatchEvent(new Event('change', { bubbles: true }))
      })
    }
    const [managerModel, leadModel] = dialog.querySelectorAll<HTMLInputElement>('fieldset input')
    type(managerModel, 'old')
    type(leadModel, 'chosen')
    await refresh(['beta', 'claude', 'codex'])
    expect(picked(dialog)).toEqual(['claude', 'claude'])
    await refresh(['codex'])
    expect.soft(choices(dialog)).toEqual([['codex'], ['claude', 'codex']])
    expect.soft(picked(dialog)).toEqual(['codex', 'claude'])
    const submit = dialog.querySelector<HTMLButtonElement>('button[type="submit"]')!
    await act(async () => submit.click())
    expect.soft(addProject).toHaveBeenCalledWith({
      title: 'First', manager: { harness: 'codex', model: null }, lead: { harness: 'claude', model: 'chosen' },
    })
    await refresh(['codex'], [])
    expect.soft(picked(dialog)).toEqual(['codex', 'codex'])
    await act(async () => submit.click())
    expect.soft(addProject).toHaveBeenNthCalledWith(2, {
      title: 'First', manager: { harness: 'codex', model: null }, lead: { harness: 'codex', model: null },
    })
    await refresh()
    expect.soft(submit.disabled).toBe(true)
    expect.soft(picked(dialog)).toEqual([])
    await act(async () => submit.click())
    expect(addProject).toHaveBeenCalledTimes(2)
  } finally {
    act(() => root.unmount())
    host.remove()
    vi.useRealTimers()
  }
})
