// A project's manager (page.md 6.1): what its harness reported (the model it runs, its version)
// and its name are drawn as text, in the view's line, its tooltip, and the line where it is
// referred to (a direction control shown, not obeyed: security.md "Shown as text").
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import i18n from 'i18next'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Live } from '../api/live'
import type { Agent, Cause, Machine } from '../api/wire'
import { LiveContext } from '../api/useLive'
import { Manager } from './Manager'
import { ManagerLine } from './ManagerLine'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const RLO = '‮'
const manager: Agent = {
  id: 'mgr-id', machine: 'm', project: 'p', intent: null, role: 'manager', name: `mgr ${RLO}one`, harness: 'claude', model: null, generation: 1, turn: 1,
  state: 'idle', state_since_ms: 1000, unusable_reason: null, unusable_since_ms: null, started_by: { kind: 'user' }, start_error: null,
  runs_model: `opus ${RLO}x`, runs_version: `2.1 ${RLO}beta`, closed_generation: null, blind: null, start_again: false, situation: { row: 'idle' },
}

const machines: Machine[] = [
  { id: 'south', name: 'Desk', state: 'active', version: null, connected: true, ever_connected: true, heard_at_ms: null, harnesses: [] },
  { id: 'north', name: 'Studio', state: 'active', version: null, connected: false, ever_connected: true, heard_at_ms: 1, harnesses: [] },
]
let current = manager
vi.mock('../api/calls', () => ({
  project: async () => ({ project: { id: 'p' }, manager: current }),
  liveAgents: async () => [manager],
  machines: async () => ({ items: machines }),
}))
vi.mock('../agents/output/Output', () => ({ Output: () => null }))
vi.mock('../app/route', async orig => ({ ...(await orig<object>()), go: () => {} }))

let root: Root, host: HTMLDivElement
beforeEach(() => {
  current = manager
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
  document.body.innerHTML = ''
})

const draw = async (node: React.ReactNode) => {
  await act(async () =>
    root.render(
      <LiveContext.Provider value={new Live({ hidden: () => false }, () => 0)}>
        <TooltipProvider delayDuration={0}>{node}</TooltipProvider>
      </LiveContext.Provider>,
    ),
  )
  await act(async () => {})
}

it("the view's tooltip draws the model and version the harness reported as text", async () => {
  await draw(<Manager project="p" />)
  const pick = host.querySelector<HTMLButtonElement>('[data-manager] [data-pick]')!
  await act(async () => pick.focus())
  const tip = document.querySelector('[role="tooltip"]')!
  expect(tip.textContent).toContain(`opus ⟨U+202E⟩x`)
  expect(tip.textContent).toContain(`2.1 ⟨U+202E⟩beta`)
  expect(tip.textContent).not.toContain(RLO)
})

it("the line where the manager is referred to draws its name as text", async () => {
  await draw(<ManagerLine project="p" manager={manager} />)
  const line = host.querySelector('[data-manager-line]')!
  expect(line.textContent).toContain('mgr ⟨U+202E⟩one')
  expect(line.textContent).not.toContain(RLO)
})

it('the line where the manager is referred to says what it runs in the background, and its hint has the sentence whole', async () => {
  await draw(<ManagerLine project="p" manager={{ ...manager, background: { text: `build ${RLO}x`, count: 2 } }} />)
  const says = host.querySelector('[data-manager-line] span.truncate')!
  expect(says.textContent).toMatch(/^idle since .* · 2 background commands running, first: “\u2068build ⟨U\+202E⟩x\u2069”$/)
  expect(says.getAttribute('title')).toBe(says.textContent)
})

it('a closed manager with processes left keeps its restart button on the reference line', async () => {
  const closed: Agent = { ...manager, state: 'closed', closed_generation: 1, situation: { row: 'closed_running', running: 2 }, start_again: true }
  await draw(<ManagerLine project="p" manager={closed} />)
  expect(host.querySelector('[data-manager-line] button')?.textContent).toBe('Start again')
})

it('a manager working on another machine has no restart button on its reference line', async () => {
  const working: Agent = { ...manager, machine: 'north', state: 'working', situation: { row: 'working' }, start_again: true }
  await draw(<ManagerLine project="p" manager={working} machines={machines} />)
  const line = host.querySelector('[data-manager-line]')!
  expect(line.textContent).toContain('working, turn 1')
  expect(line.querySelector('button')).toBeNull()
})

it('keeps the file refusal on the manager’s line in the rail', async () => {
  await draw(<ManagerLine project="p" manager={{ ...manager, file_refusal: 'older' }} />)
  expect(host.querySelector('[data-manager-line]')!.textContent).toContain("this agent's file is older than what was stored from it")
})

it.each([
  ['en', ['stopped: its process is gone', 'stopped: the program reported: exit ⟨U+202E⟩1', 'stopped: update workriver on Studio: it is older than where the data service runs', 'stopped: made before']],
  ['zh-CN', ['已停止：它的进程已不在', '已停止：程序报告：exit ⟨U+202E⟩1', '已停止：请更新 Studio 上的 workriver：它比数据服务那边的旧', '已停止：made before']],
  ['ja', ['停止：プロセスがなくなりました', '停止：プログラムの報告：exit ⟨U+202E⟩1', '停止：Studio の workriver を更新してください：データサービス側より古いです', '停止：made before']],
] as const)('why it stopped is said in the page\'s language, the program\'s own words and an old record\'s as they are (%s)', async (lang, said) => {
  const previous = i18n.language
  try {
    await i18n.changeLanguage(lang)
    const causes: Cause[] = [{ kind: 'process_gone' }, { kind: 'reported', text: 'exit \u202e1' }, { kind: 'machine_older', machine: 'Studio' }, { kind: 'text', text: 'made before' }]
    for (const [k, start_error] of causes.entries()) {
      await draw(<ManagerLine project="p" manager={{ ...manager, state: 'stopped', situation: { row: 'stopped' }, start_error }} />)
      expect(host.querySelector('[data-manager-line] span.truncate')!.textContent).toBe(said[k])
    }
  } finally {
    await act(async () => void (await i18n.changeLanguage(previous)))
  }
})

it.each([
  ['en', 'claude has not been added.', 'claude was not found or cannot be run.'],
  ['zh-CN', '还没添加 claude。', '找不到 claude 或无法执行。'],
  ['ja', 'claude が追加されていません。', 'claude が見つからないか、実行できません。'],
])('missing_program distinguishes the registration from the executable (%s)', async (lang, absent, missing) => {
  const previous = i18n.language
  try {
    await i18n.changeLanguage(lang)
    for (const [code, expected] of [['not_added', absent], ['cannot_run', missing]] as const) {
      const stopped: Agent = { ...manager, machine: 'north', state: 'stopped', start_again: true, situation: { row: 'stopped' }, harness_error: code, start_error: { kind: 'text', text: 'fallback' } }
      await draw(<ManagerLine project="p" manager={stopped} machines={machines} />)
      const words = host.querySelector('[data-manager-line] span.truncate')!.textContent
      expect(words).toContain(expected)
      expect(words).toContain('mgr ⟨U+202E⟩one')
      expect(words).toContain('Studio')
      expect(words).not.toContain('north')
    }
  } finally {
    await act(async () => void (await i18n.changeLanguage(previous)))
  }
})

it('names the failed machine in the manager view as well as the rail', async () => {
  current = { ...manager, machine: 'north', state: 'stopped', start_again: true, situation: { row: 'stopped' }, harness_error: 'cannot_run' }
  await draw(<Manager project="p" />)
  expect(host.querySelector('[data-says]')!.textContent).toContain('Studio')
})

it('its machine removed, the reference line says the way out where "start again" would be', async () => {
  const closed: Agent = { ...manager, state: 'closed', closed_generation: 1, situation: { row: 'closed', by: { kind: 'user' } } }
  await draw(<ManagerLine project="p" manager={closed} />)
  expect(host.querySelector('[data-note]')).toBeNull()
  await draw(<ManagerLine project="p" manager={{ ...closed, removed_machine: `nor${RLO}th` }} />)
  expect(host.querySelector('button')).toBeNull()
  const note = host.querySelector('[data-note]')!.textContent!
  expect(note).toContain('nor⟨U+202E⟩th was removed. Choose another machine in project settings')
  expect(note).toContain('hasn’t been pushed stays on')
})
