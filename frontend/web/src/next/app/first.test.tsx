import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { describe, expect, it, vi } from 'vitest'
import i18n from 'i18next'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { machines } from '../api/calls'
import { Live, READ_EVERY_MS } from '../api/live'
import { LiveContext } from '../api/useLive'
import type { Harness } from '../api/wire'
import { Column } from '../projects/Column'
import { SharedProjects } from '../projects/shared'
import { Middle } from './Middle'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

vi.mock('../api/calls', () => ({ machines: vi.fn() }))

const machine = (installed: boolean) => {
  const harness: Harness = {
    harness: 'codex', installed, path: installed ? '/bin/codex' : null, version: installed ? '1.0' : null, models: null,
    seen_at_ms: 1, passed_version: null, check_result: null, check_summary: null, checked_at_ms: null, quota_seen_at_ms: null,
  }
  return { this: 'here', items: [{ id: 'here', name: 'desk', state: 'active' as const, sign_in: [], harnesses: [harness] }] }
}

describe.each([
  {
    lang: 'en', add: 'Add a project',
    lead: "A project holds its repositories, its manager and its intents. With no harness yet, first open Machines and choose Add harness on this machine's card.",
    missing: 'No harness to pick yet: add one first under Machines → Add harness.',
    ready: "Add starts the project's manager on this machine. Repositories can be added later.",
  },
  {
    lang: 'zh-CN', add: '添加项目',
    lead: '项目包含它的仓库、manager 和 intent。还没有 harness 时，先到「机器」，在这台机器的卡片上点「添加 Harness」并确认。',
    missing: '还没有可选的 harness：先到「机器」→「添加 Harness」确认一个程序。',
    ready: '点「添加」后，workriver 会在这台机器上启动项目的 manager。仓库可以稍后再加。',
  },
  {
    lang: 'ja', add: 'プロジェクトを追加',
    lead: 'プロジェクトはリポジトリ、manager、intent をまとめます。harness がまだなければ、先に「マシン」を開き、このマシンのカードで「ハーネスを追加」を選びます。',
    missing: '選べる harness がまだありません。先に「マシン」→「ハーネスを追加」で追加してください。',
    ready: '「追加」でこのマシン上にプロジェクトの manager が起動します。リポジトリは後から追加できます。',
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
      vi.mocked(machines).mockReset().mockRejectedValueOnce(new Error('read failed')).mockResolvedValueOnce(machine(false)).mockResolvedValueOnce(machine(true))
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
      const description = () => dialog.querySelector('[data-slot="dialog-description"]')?.textContent
      expect.soft(description()).toBe(missing)
      expect(dialog.textContent).not.toContain(ready)
      live.notice({ kinds: ['agents'] })
      await act(() => vi.advanceTimersByTimeAsync(READ_EVERY_MS))
      expect.soft(description()).toBe(ready)
      expect(dialog.textContent).not.toContain(missing)
    } finally {
      act(() => root.unmount())
      host.remove()
      vi.useRealTimers()
      await i18n.changeLanguage(previous)
    }
  })
})
