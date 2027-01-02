// The machines (page.md 6.2): what a machine, a harness or an agent wrote is drawn as text (a
// direction control shown, not obeyed: security.md "Shown as text"); each agent of the
// processes by its name; the output files warned of by the service's total; another machine's
// refusal in its own words with "try again".
import { execFileSync } from 'node:child_process'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import i18n from 'i18next'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Live } from '../api/live'
import { Refused } from '../api/client'
import type { Harness, Listed, Load, Machine, MachineProcesses, Package } from '../api/wire'
import { LiveContext } from '../api/useLive'
import { bytes } from './Load'
import { joinCommand, Machines } from './Machines'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const RLO = '‮'
const GiB = 1024 ** 3

const svc = vi.hoisted(() => ({ pack: undefined as Package | undefined, more: [] as Machine[], details: {} as Partial<Machine>, processes: null as unknown, refuse: null as unknown, processReads: 0 }))
vi.mock('../api/calls', () => ({
  removeHarness: vi.fn(async () => ({ machine: here })),
  harnesses: vi.fn(async () => ({ request: 'check', machine: 'here', programs: [
    { harness: 'claude', path: '/bin/claude', version: `2.1.340${RLO}<i>text</i>`, reason: null },
  ] })),
  machines: async () => ({ items: [here, { ...far, ...svc.details }, ...svc.more], this: 'here', socket: '/case/data/api.sock', package: svc.pack }),
  machineProcesses: async () => {
    svc.processReads++
    if (svc.refuse !== null) throw svc.refuse
    return svc.processes
  },
  addMachine: async ({ id, name }: { id: string; name: string }) => ({ machine: { id, name } }),
  sweep: vi.fn(async () => ({ sweep: { id: 's1' } })),
  sweepState: () => new Promise(() => {}),
  load: vi.fn(async (): Promise<Load> => ({
    step_seconds: 5,
    samples: [{ at: 1, cpu: 3, mem_used: GiB, mem_total: 2 * GiB, swap_used: 0, swap_total: 0, disks: [{ path: `/home/${RLO}x`, free: GiB, total: 2 * GiB }] }],
    error: `cannot ${RLO}read`,
  })),
}))
vi.mock('../app/route', () => ({ go: () => {} }))

const harness = (over: Partial<Harness>): Harness => ({
  harness: 'codex', path: '/bin/codex', version: '1.0', models: null, seen_at_ms: 1, passed_version: null, check_result: null, check_summary: null,
  checked_at_ms: null, quota_seen_at_ms: null, ...over,
})
const here: Machine = {
  id: 'here', version: '1.2', connected: true, ever_connected: true, heard_at_ms: null, name: `desk ${RLO}top`, state: 'active', sign_in: [],
  harnesses: [harness({ version: `0.1 ${RLO}beta`, path: `/opt/${RLO}codex` }), harness({ harness: 'claude', check_summary: `exit ${RLO}1`, check_result: 'failed' })],
}
const far: Machine = { id: 'far', version: null, connected: false, ever_connected: false, heard_at_ms: 1700000000000, name: `far ${RLO}away`, state: 'active', sign_in: [], harnesses: [] }
const proc = (pid: number, agent: string): Listed => ({ machine: 'here', pid, start: 1_700_000_000_000_000, boot: 'b', found: { marker: `${agent}:1` }, agent, sidecar: false, fence: 1, command: `cmd ${pid}`, listed: 'generation' })
const processes = (over: Partial<MachineProcesses> = {}): MachineProcesses => ({
  items: [proc(1, 'a1'), proc(2, 'a2')],
  complete: true,
  // The files the reader may read sum to 4 GiB; the service's total, every file's, is 12 GiB.
  files: [{ agent: 'a1', size: 2 * GiB }, { agent: 'a2', size: 2 * GiB }],
  total: 12 * GiB,
  names: { a1: `worker ${RLO}1`, a2: 'worker-2' },
  ...over,
})

let root: Root, host: HTMLDivElement
beforeEach(() => {
  svc.details = {}
  svc.pack = undefined
  svc.more = []
  svc.processes = processes()
  svc.refuse = null
  svc.processReads = 0
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
  document.body.innerHTML = ''
})

const show = async (open?: string) => {
  await act(async () =>
    root.render(
      <LiveContext.Provider value={new Live({ hidden: () => false }, () => 0)}>
        <TooltipProvider>
          <Machines open={open} />
        </TooltipProvider>
      </LiveContext.Provider>,
    ),
  )
  await act(async () => {})
}
const card = (id: string) => host.querySelector<HTMLElement>(`[data-machine-card="${id}"]`)!
/** Each field of the open dialog, in its order. */
const fill = (...values: string[]) =>
  act(async () =>
    document.querySelectorAll<HTMLInputElement>('[role="dialog"] input').forEach((input, n) => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, values[n])
      input.dispatchEvent(new Event('input', { bubbles: true }))
    }),
  )

it.each([
  ['en', 'No harness added yet.', 'Add harness'],
  ['zh-CN', '还没有添加 harness。', '添加 Harness'],
  ['ja', 'まだ harness が追加されていません。', 'ハーネスを追加'],
])('machine_card_says_none_added_yet (%s)', async (lang, empty, add) => {
  const previous = i18n.language
  try {
    await i18n.changeLanguage(lang)
    await show('far')
    expect(card('far').textContent).toContain(add)
    expect(card('far').textContent).toContain(empty)
  } finally {
    await act(async () => void (await i18n.changeLanguage(previous)))
  }
})

it("draws what machines, harnesses and the load wrote as text, a direction control shown", async () => {
  await show()
  const c = card('here')
  expect(c.textContent).toContain('desk ⟨U+202E⟩top')
  expect(card('far').textContent).toContain('far ⟨U+202E⟩away')
  expect(c.querySelector('[data-harness="codex"]')!.textContent).toContain('0.1 ⟨U+202E⟩beta')
  expect(c.querySelector('[data-harness="codex"] [data-path]')!.getAttribute('data-path')).toBe('/opt/⟨U+202E⟩codex')
  expect(c.querySelector('[data-harness="claude"] [data-test]')!.textContent).toContain('exit ⟨U+202E⟩1')
  expect(c.querySelector('[data-load]')!.textContent).toContain('/home/⟨U+202E⟩x')
  expect(c.querySelector('[data-load]')!.textContent).toContain('cannot ⟨U+202E⟩read')
  expect(host.textContent).not.toContain(RLO)
})

it("names each agent by the answer's names, in the groups, the files and the dialog, and warns by the total", async () => {
  await show()
  const c = card('here')
  expect(c.querySelector('[data-agent="a1"] [data-agent-name]')!.textContent).toBe('worker ⟨U+202E⟩1')
  expect(c.querySelector('[data-file="a2"]')!.textContent).toContain('worker-2')
  // The files listed sum to under 10 GiB; the service's total is over it, and is the one shown.
  expect(c.querySelector('[data-files-large]')).not.toBeNull()
  expect(c.querySelector('[data-files] h3')!.textContent).toContain(`${bytes(12 * GiB, 'en')} in all`)
  await act(async () => c.querySelector<HTMLButtonElement>('[data-act="pickAll"]')!.click())
  await act(async () => c.querySelector<HTMLButtonElement>('[data-act="sweep"]')!.click())
  const dialog = document.querySelector('[role="dialog"] [data-asking]')!
  expect(dialog.textContent).toContain('worker ⟨U+202E⟩1')
  expect(dialog.textContent).toContain('worker-2')
  expect(document.body.textContent).not.toContain(RLO)
})

it('shows a read failure under its agent even without a listed process', async () => {
  svc.processes = processes({ items: [], files: [], complete: false, incomplete: [], incomplete_by_agent: { a2: [`cannot ${RLO}read`] } })
  await show()
  const list = card('here').querySelector('[data-machine-processes]')!
  const agent = list.querySelector('[data-agent="a2"]')
  expect(agent).not.toBeNull()
  expect(agent?.textContent).toContain('worker-2')
  expect(agent?.textContent).toContain('This list is not complete')
  expect(agent?.textContent).toContain('cannot ⟨U+202E⟩read')
  expect(list.querySelector('[data-group="leftovers"]')!.textContent).not.toContain('This list is not complete')
})

it("warns of nothing while the service's total is not over 10 GiB, whatever the files listed sum to", async () => {
  svc.processes = processes({ files: [{ agent: 'a1', size: 6 * GiB }, { agent: 'a2', size: 6 * GiB }], total: GiB })
  await show()
  expect(card('here').querySelector('[data-files-large]')).toBeNull()
  expect(card('here').querySelector('[data-files] h3')!.textContent).toContain(`${bytes(GiB, 'en')} in all`)
})

it.each<[string, Partial<MachineProcesses>, string[]]>([
  ['what the copies take, and its git', { copies: { state: 'measured', bytes: 3 * GiB }, git: { state: 'found', version: `2.54.0${RLO}` } }, [`代码副本：共 ${bytes(3 * GiB, 'zh-CN')}`, 'Git 2.54.0⟨U+202E⟩']],
  ['copies not measured in time', { copies: { state: 'unfinished' } }, ['代码副本：没有量完']],
  ['copies that cannot be read', { copies: { state: 'unreadable' } }, ['代码副本：读不出来']],
  ['no git', { git: { state: 'missing' } }, ['找不到 Git']],
  ['a git too old', { git: { state: 'too_old', version: '2.39.3', required: '2.45' } }, ['desk ⟨U+202E⟩top 的 Git 版本是 2.39.3。读取代码需要 Git 2.45 或更高版本。']],
  ['nothing where it is not known', {}, []],
])('says of the code on the machine: %s', async (_, what, words) => {
  svc.processes = processes(what)
  try {
    await i18n.changeLanguage('zh-CN')
    await show()
    expect([...card('here').querySelectorAll('[data-code-here] p')].map(p => p.textContent)).toEqual(words)
  } finally {
    await act(async () => void (await i18n.changeLanguage('en')))
  }
})

it.each([
  ['en', 'The machine is cut off.','The machine could not complete the read.', 'No reading yet.', 'none', 'The machine could not complete the read. The reply is too large to send.'],
  ['zh-CN', '机器已断线。', '机器读取失败。', '还没有读数。', '无', '机器读取失败，答复太大，无法发送。'],
  ['ja', 'マシンが切断されています。', 'マシンでの読み取りに失敗しました。', 'まだ読み取りがありません。', 'なし', 'マシンでの読み取りに失敗しました。応答が大きすぎて送信できません。'],
])('visible_load distinguishes a remote cut, failed read and empty answer (%s)', async (lang, cut, failed, noLoad, none, large) => {
  const { load } = await import('../api/calls')
  const previous = i18n.language
  try {
    await i18n.changeLanguage(lang)
    svc.details = { ever_connected: true }
    const refusal = (code: string) => new Refused(code === 'machine.read_failed' ? 503 : 422, { kind: code === 'machine.read_failed' ? 'unavailable' : 'invalid', code, params: { machine: 'far' }, message: 'unused' })
    const check = (words: string) => {
      for (const section of ['[data-load]', '[data-machine-processes]'])
        expect(card('far').querySelector(section + ' [data-failed]')?.textContent).toContain(words)
      expect(card('far').querySelector('[data-group]')).toBeNull()
    }
    const retry = () => act(async () => {
      for (const b of card('far').querySelectorAll<HTMLButtonElement>('[data-act="tryAgain"], [data-act="readAgain"]')) b.click()
    })
    svc.refuse = refusal('machine.cut_off')
    vi.mocked(load).mockRejectedValueOnce(svc.refuse)
    await show('far')
    check(cut)
    svc.refuse = refusal('machine.read_failed')
    vi.mocked(load).mockRejectedValueOnce(svc.refuse)
    await retry()
    check(failed)
    svc.refuse = refusal('machine.read_too_large')
    vi.mocked(load).mockRejectedValueOnce(svc.refuse)
    await retry()
    check(large)
    svc.refuse = null
    svc.processes = processes({ items: [], files: [], total: 0 })
    vi.mocked(load).mockResolvedValueOnce({ step_seconds: 5, samples: [], error: null })
    await retry()
    expect(card('far').querySelector('[data-load]')?.textContent).toContain(noLoad)
    expect(card('far').querySelector('[data-group="agents"]')?.textContent).toContain(none)
    expect(svc.processReads).toBe(4)
  } finally {
    await act(async () => void (await i18n.changeLanguage(previous)))
  }
})

it('visible_load defers a hidden open and never polls the process list', async () => {
  const { load } = await import('../api/calls')
  const visibility = vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden')
  vi.useFakeTimers()
  vi.mocked(load).mockClear()
  try {
    await show()
    expect(svc.processReads).toBe(0)
    expect(load).not.toHaveBeenCalled()
    visibility.mockReturnValue('visible')
    await act(async () => { document.dispatchEvent(new Event('visibilitychange')) })
    expect(svc.processReads).toBe(1)
    expect(load).toHaveBeenCalledExactlyOnceWith('here')
    await act(async () => { await vi.advanceTimersByTimeAsync(30_000) })
    expect(load).toHaveBeenCalledTimes(3)
    expect(svc.processReads).toBe(1)
    await act(async () => host.querySelector<HTMLButtonElement>('[data-act="readAgain"]')!.click())
    expect(svc.processReads).toBe(2)
  } finally {
    vi.useRealTimers()
    visibility.mockRestore()
  }
})

it('visible_load keeps the rows while an open machine is cut off, and a pick holds again once its process is confirmed', async () => {
  const { load } = await import('../api/calls')
  vi.mocked(load).mockClear()
  svc.details = { connected: true, ever_connected: true }
  svc.processes = processes({ items: [{ ...proc(5, 'a1'), machine: 'far' }] })
  await show('far')
  const c = card('far')
  await act(async () => c.querySelector<HTMLInputElement>('input[type="checkbox"]')!.click())
  expect(c.querySelector('[data-act="sweep"]')).not.toBeNull()
  expect(c.querySelector('[data-files]')).not.toBeNull()
  expect(c.querySelector('[data-load-now]')).not.toBeNull()
  svc.details.connected = false
  svc.refuse = new Refused(422, { kind: 'invalid', code: 'machine.cut_off', params: { machine: 'far' }, message: 'unused' })
  vi.mocked(load).mockRejectedValueOnce(svc.refuse)
  await show('far')
  expect(c.querySelector('[data-load-now]')).toBeNull()
  // The rows and the pick stay, and nothing can be done with them.
  const box = () => c.querySelector<HTMLInputElement>('input[type="checkbox"]')!
  expect([box().checked, box().disabled]).toEqual([true, true])
  const end = c.querySelector<HTMLButtonElement>('[data-act="sweep"]')!
  expect(end.getAttribute('aria-disabled')).toBe('true')
  await act(async () => end.click())
  expect(document.querySelector('[role="dialog"]')).toBeNull()
  for (const section of ['[data-load]', '[data-machine-processes]'])
    expect(c.querySelector(section + ' [data-failed]')?.textContent).toContain('The machine is cut off.')
  svc.details.connected = true
  svc.refuse = null
  await show('far')
  expect(c.querySelector('[data-load-now]')).not.toBeNull()
  expect(c.querySelector('[data-files]')).not.toBeNull()
  expect([box().checked, box().disabled]).toEqual([true, false])
  expect(end.hasAttribute('aria-disabled')).toBe(false)
  // An unrelated notice leaves both reads alone.
  svc.details.version = '2.0'
  await show('far')
  expect(svc.processReads).toBe(3)
  expect(load).toHaveBeenCalledTimes(3)
})

it('process_target drops the selection when pid and start recur after reboot', async () => {
  const p = proc(5, 'a1')
  svc.processes = processes({ items: [p] })
  await show()
  await act(async () => host.querySelector<HTMLInputElement>('input[type="checkbox"]')!.click())
  expect(host.querySelector('[data-act="sweep"]')).not.toBeNull()
  svc.processes = processes({ items: [{ ...p, boot: 'next' }] })
  await act(async () => host.querySelector<HTMLButtonElement>('[data-act="readAgain"]')!.click())
  expect(host.querySelector<HTMLInputElement>('input[type="checkbox"]')?.checked).toBe(false)
  expect(host.querySelector('[data-act="sweep"]')).toBeNull()
})

it('process_target never retargets a selected pid to another machine or start', async () => {
  const { sweep } = await import('../api/calls')
  const p = proc(5, 'a1')
  svc.processes = processes({ items: [p] })
  await show()
  const click = (sel: string) => act(async () => host.querySelector<HTMLElement>(sel)!.click())
  await click('input[type="checkbox"]')
  expect(host.querySelector('[data-act="sweep"]')).not.toBeNull()
  svc.processes = processes({ items: [{ ...p, start: p.start + 1 }] })
  await click('[data-act="readAgain"]')
  expect(host.querySelector('[data-act="sweep"]')).toBeNull()
  await click('input[type="checkbox"]')
  const remote = { ...p, machine: 'far', start: p.start + 1 }
  svc.details = { connected: true, ever_connected: true }
  svc.processes = processes({ items: [remote] })
  await show('far')
  expect(host.querySelector('[data-act="sweep"]')).toBeNull()
  await click('input[type="checkbox"]')
  await click('[data-act="sweep"]')
  await act(async () => document.querySelector<HTMLButtonElement>('[role="dialog"] button[type="submit"]')!.click())
  expect(sweep).toHaveBeenCalledExactlyOnceWith('far', [remote])
})

it('process_target rejects a list for another machine even if pid and start match', async () => {
  const p = proc(5, 'a1')
  svc.processes = processes({ items: [p] })
  await show()
  await act(async () => host.querySelector<HTMLInputElement>('input[type="checkbox"]')!.click())
  svc.processes = processes({ items: [{ ...p, machine: 'far' }] })
  await act(async () => host.querySelector<HTMLButtonElement>('[data-act="readAgain"]')!.click())
  expect(host.querySelector('[data-machine-processes] [data-failed]')).not.toBeNull()
  await act(async () => host.querySelector<HTMLButtonElement>('[data-act="sweep"]')!.click())
  expect(document.querySelector('[role="dialog"]')).toBeNull()
})

it('a reading at a reconnection marks what is gone, holds what is new, and "read again" draws the list anew', async () => {
  svc.details = { connected: true, ever_connected: true }
  const far = (pid: number, over: Partial<Listed> = {}) => ({ ...proc(pid, 'a1'), machine: 'far', ...over })
  svc.processes = processes({ items: [far(5), far(6), far(7)] })
  await show('far')
  const c = card('far')
  const pids = () => [...c.querySelectorAll('[data-group] [data-pid]')].map(e => `${e.getAttribute('data-pid')}${e.querySelector('[data-gone]') ? ' gone' : ''}`)
  const control = (name: string) => c.querySelector<HTMLButtonElement>(`[data-machine-processes] [data-act="${name}"]`)
  await act(async () => control('pickAll')!.click())
  expect(control('sweep')!.textContent).toBe('End these 3')
  svc.details.connected = false
  svc.refuse = new Refused(422, { kind: 'invalid', code: 'machine.cut_off', params: { machine: 'far' }, message: 'unused' })
  await show('far')
  expect(pids()).toEqual(['5', '6', '7'])
  svc.details.connected = true
  svc.refuse = null
  // 6 ended; 7's pid is another process's now; one is new; the order is another.
  svc.processes = processes({ items: [far(8), far(7, { start: 1 }), far(5)] })
  await show('far')
  expect(pids()).toEqual(['5', '6 gone', '7 gone'])
  expect([...c.querySelectorAll<HTMLInputElement>('input[type="checkbox"]')].map(b => [b.checked, b.disabled])).toEqual([[true, false], [false, true], [false, true]])
  expect(control('sweep')!.textContent).toBe('End this one')
  expect(control('redraw')!.textContent).toBe('list changed (4): redraw')
  await act(async () => control('readAgain')!.click())
  expect(pids()).toEqual(['8', '7', '5'])
  expect(control('redraw')).toBeNull()
})

/** The far card with 5 and 6 picked, and its machine cut and back by hand. */
const picked = async () => {
  const { sweep } = await import('../api/calls')
  vi.mocked(sweep).mockClear()
  const far = (pid: number, over: Partial<Listed> = {}) => ({ ...proc(pid, 'a1'), machine: 'far', ...over })
  svc.details = { connected: true, ever_connected: true }
  svc.processes = processes({ items: [far(5), far(6)] })
  await show('far')
  const control = (name: string) => card('far').querySelector<HTMLButtonElement>(`[data-machine-processes] [data-place="${name}"]`)!
  await act(async () => control('pickAll').click())
  return {
    sweep, far, control,
    dialog: () => document.querySelector('[role="dialog"]'),
    submit: () => document.querySelector<HTMLButtonElement>('[role="dialog"] button[type="submit"]')!,
    send: () => act(async () => void document.querySelector('[role="dialog"] form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }))),
    cut: async () => {
      svc.details.connected = false
      svc.refuse = new Refused(422, { kind: 'invalid', code: 'machine.cut_off', params: { machine: 'far' }, message: 'unused' })
      await show('far')
    },
    back: async (read: unknown) => {
      svc.details.connected = true
      svc.refuse = null
      svc.processes = read
      await show('far')
    },
  }
}

it.each([
  ['one is gone', (far: (pid: number, over?: Partial<Listed>) => Listed) => processes({ items: [far(5)] })],
  ['a pid is another process now', (far: (pid: number, over?: Partial<Listed>) => Listed) => processes({ items: [far(5), far(6, { start: 1 })] })],
  ['the reading has not answered', () => new Promise(() => {})],
])('an open "end" sends nothing when %s: it says so in place', async (_, read) => {
  const x = await picked()
  await act(async () => x.control('sweep').click())
  expect(x.submit().disabled).toBe(false)
  await x.cut()
  // The latest reading failed.
  expect(x.submit().disabled).toBe(true)
  await x.send()
  await x.back(read(x.far))
  expect(x.submit().disabled).toBe(true)
  expect(x.dialog()!.querySelector('[data-invalid]')!.textContent).not.toBe('')
  // What was asked about is not exchanged for something else.
  expect(x.dialog()!.querySelectorAll('[data-asking] [data-pid]')).toHaveLength(2)
  await x.send()
  expect(x.sweep).not.toHaveBeenCalled()
})

it('an open "end" goes on once a reading confirms every process again, and sends those', async () => {
  const x = await picked()
  await act(async () => x.control('sweep').click())
  await x.cut()
  await x.back(processes({ items: [x.far(6), x.far(5), x.far(7)] }))
  expect(x.dialog()!.querySelector('[data-invalid]')).toBeNull()
  await x.send()
  expect(x.sweep).toHaveBeenCalledExactlyOnceWith('far', [x.far(5), x.far(6)])
})

it('"end" held across a reading that has one no more opens nothing', async () => {
  const x = await picked()
  const pointer = (type: string) => act(async () => void x.control('sweep').dispatchEvent(new PointerEvent(type, { bubbles: true, button: 0, pointerId: 1 })))
  await pointer('pointerdown')
  await x.cut()
  await x.back(processes({ items: [x.far(5)] }))
  await pointer('pointerup')
  await act(async () => void x.control('sweep').dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 1 })))
  expect(x.dialog()).toBeNull()
  await act(async () => x.control('sweep').click())
  expect(x.dialog()!.querySelectorAll('[data-asking] [data-pid]')).toHaveLength(1)
})

it('a process that stays and changes its group waits for the redraw, and the question names it where the list does', async () => {
  const x = await picked()
  await x.cut()
  await x.back(processes({ items: [x.far(5), x.far(6, { listed: 'leftover' })] }))
  const group = (of: ParentNode) => of.querySelector('[data-pid="6"]')!.closest('[data-group]')!.getAttribute('data-group')
  expect(group(card('far'))).toBe('agents')
  expect(x.control('redraw').textContent).toBe('list changed (1): redraw')
  await act(async () => x.control('sweep').click())
  expect(x.dialog()!.querySelector('[data-asking]')!.children).toHaveLength(1)
  await act(async () => [...document.querySelectorAll<HTMLButtonElement>('[role="dialog"] form button[type="button"]')][0]!.click())
  await act(async () => x.control('redraw').click())
  expect(group(card('far'))).toBe('leftovers')
  expect(card('far').querySelector('[data-machine-processes] [data-act="redraw"]')).toBeNull()
})

it('an open card of a machine removed elsewhere keeps the room of its load, and reads it no more', async () => {
  const { load } = await import('../api/calls')
  svc.details = { connected: true, ever_connected: true }
  await show('far')
  const room = card('far').querySelector('[data-load]')!
  vi.mocked(load).mockClear()
  svc.details = { state: 'removed', ever_connected: true }
  await show('far')
  expect(card('far').querySelector('[data-load]')).toBe(room)
  expect(room.classList.contains('invisible')).toBe(true)
  expect(load).not.toHaveBeenCalled()
  // Opened again it has none.
  await show('here')
  await show('far')
  expect(card('far').querySelector('[data-load]')).toBeNull()
})

it('what could not be read of an agent, no longer so at a reconnection, leaves its place empty until the reader redraws', async () => {
  svc.details = { connected: true, ever_connected: true }
  svc.processes = processes({ items: [{ ...proc(5, 'a1'), machine: 'far' }], complete: false, incomplete_by_agent: { a1: ['cannot read'] } })
  await show('far')
  const c = card('far')
  const note = () => c.querySelector('[data-agent="a1"] .invisible')
  expect(note()).toBeNull()
  svc.details.connected = false
  await show('far')
  svc.processes = processes({ items: [{ ...proc(5, 'a1'), machine: 'far' }] })
  svc.details.connected = true
  await show('far')
  expect(note()!.textContent).toContain('cannot read')
  const redraw = c.querySelector<HTMLButtonElement>('[data-machine-processes] [data-act="redraw"]')!
  expect(redraw.textContent).toBe('list changed: redraw')
  await act(async () => redraw.click())
  expect(c.textContent).not.toContain('cannot read')
})

it('a machine added elsewhere waits for the reader; the one they add themselves is drawn when it is read', async () => {
  const cards = () => [...host.querySelectorAll('[data-machine-card]')].map(e => e.getAttribute('data-machine-card'))
  await show()
  svc.more = [{ ...far, id: 'other', name: 'other' }]
  await show()
  expect(cards()).toEqual(['here', 'far'])
  const redraw = host.querySelector<HTMLButtonElement>('[data-machines] [data-act="redraw"]')!
  expect(redraw.textContent).toBe('list changed (1): redraw')
  await act(async () => redraw.click())
  expect(cards()).toEqual(['here', 'far', 'other'])
  await act(async () => host.querySelector<HTMLButtonElement>('[data-add-machine]')!.click())
  await fill('mine', 'always-on')
  await act(async () => document.querySelector<HTMLFormElement>('[role="dialog"] form')!.requestSubmit())
  const id = host.querySelector<HTMLElement>('[data-made]')!.dataset.made!
  svc.more = [...svc.more, { ...far, id, name: 'mine' }]
  await show()
  expect(cards()).toEqual(['here', 'far', 'other', id])
})

it('the head says the newest refusal on one line and counts the rest; one that appears is said', async () => {
  const refused = (at_ms: number, message: string) => ({ at_ms, reason: { kind: 'invalid' as const, code: 'future.why', params: {}, message } })
  svc.details = { ever_connected: true, connected: true, connection_refused: refused(1, 'the older') }
  await show()
  expect(card('far').querySelector('p')!.textContent).toContain('the older')
  expect(host.querySelector('[data-announce]')!.textContent).toBe('')
  svc.details.command_refused = refused(2, 'the newer')
  await show()
  expect(card('far').querySelector('p')!.textContent).toContain('the newer')
  expect(card('far').querySelector('[data-more]')!.textContent).toBe('+2')
  expect(host.querySelector('[data-announce]')!.textContent).toMatch(/^far .*the newer/)
})

it("asks before removing with the machine's name as text, saying only what happens", async () => {
  await show()
  await act(async () => card('far').querySelector<HTMLButtonElement>('[aria-label^="Actions"], button[aria-haspopup]')!.click())
  const remove = [...document.querySelectorAll('button')].find(b => b.textContent === 'Remove')!
  await act(async () => remove.click())
  const dialog = document.querySelector('[role="dialog"]')!
  expect(dialog.textContent).toContain('far ⟨U+202E⟩away')
  expect(dialog.textContent).toContain('marked closed and pending starts will fail. Processes may keep running there.')
  expect(dialog.textContent).toContain('No files will be deleted.')
  expect(dialog.textContent).toContain('It can still sign in over ssh until you remove its key on the always-on machine.')
  expect(document.body.textContent).not.toContain(RLO)
})

it('two_machine_open shows the trust warning and copies the one command that joins', async () => {
  await show()
  await act(async () => host.querySelector<HTMLButtonElement>('[data-add-machine]')!.click())
  const dialog = document.querySelector('[role="dialog"]')!
  expect(dialog.textContent).toContain('access all your workriver data')
  // What ssh would not take is said while it is typed, and cannot be sent; what is not whole yet is not said.
  const wrong = () => [dialog.querySelector('[data-invalid]') !== null, dialog.querySelector<HTMLButtonElement>('[type="submit"]')!.disabled]
  for (const [ssh, now] of [['', [false, true]], ['-p', [true, true]], ['a;b', [true, true]], ['me@', [false, true]], [' me@always-on.example ', [false, false]]] as const) {
    await fill(`new ${RLO}one`, ssh)
    expect(wrong(), ssh).toEqual(now)
  }
  await act(async () => document.querySelector<HTMLFormElement>('[role="dialog"] form')!.requestSubmit())
  expect(host.querySelector('[data-made]')!.textContent).toContain('new ⟨U+202E⟩one')
  const made = host.querySelector<HTMLElement>('[data-made]')!
  expect(made.textContent).not.toContain(RLO)
  expect(made.textContent).toContain('/case/data/api.sock')
  const writeText = vi.fn()
  vi.stubGlobal('navigator', { ...navigator, clipboard: { writeText } })
  try {
    await act(async () => made.querySelector('button')!.click())
    const command = writeText.mock.calls[0][0]
    expect(command).toBe(`workriver init --data ~/workriver-data --ssh me@always-on.example --join '{"machine_id":"${made.dataset.made}","socket":"/case/data/api.sock"}'`)
    expect(made.querySelector('code')!.textContent).toBe(command)
    // Another machine's card gives it too; this machine's own gives what it is reached by.
    for (const [id, copied] of [['far', joinCommand('far', '/case/data/api.sock')], ['here', '{"machine_id":"here","socket":"/case/data/api.sock"}']]) {
      await act(async () => card(id!).querySelector<HTMLButtonElement>('button[aria-haspopup]')!.click())
      await act(async () => document.querySelector<HTMLButtonElement>('[role="dialog"] button')!.click())
      expect(writeText.mock.lastCall![0]).toBe(copied)
      // Closed, a menu gives the focus back a little later, which would close the next one.
      const menu = card(id!).querySelector<HTMLButtonElement>('button[aria-haspopup]')!
      await act(async () => {
        menu.click()
        await vi.waitFor(() => expect(document.activeElement).toBe(menu))
      })
    }
  } finally {
    vi.unstubAllGlobals()
  }
})

it('a machine that was removed gives no command to join with, on its card or where it was added', async () => {
  await show()
  await act(async () => host.querySelector<HTMLButtonElement>('[data-add-machine]')!.click())
  await fill('mine', 'always-on')
  await act(async () => document.querySelector<HTMLFormElement>('[role="dialog"] form')!.requestSubmit())
  const id = host.querySelector<HTMLElement>('[data-made]')!.dataset.made!
  const menu = () => card(id).querySelector('button[aria-haspopup]')
  svc.more = [{ ...far, id, name: 'mine' }]
  await show()
  expect([host.querySelector('[data-made]'), menu()]).not.toContain(null)
  svc.more = [{ ...far, id, name: 'mine', state: 'removed' }]
  await show()
  expect([host.querySelector('[data-made]'), menu()]).toEqual([null, null])
})

it.each([
  ['en', 'Machine service 0.1.0, data service 0.2.0 · connected', 'Copy the upgrade command'],
  ['zh-CN', '机器服务 0.1.0，数据服务 0.2.0 · 已连接', '复制升级命令'],
  ['ja', 'マシンサービス 0.1.0、データサービス 0.2.0 · 接続中', '更新用コマンドをコピー'],
])('from the installer’s package a machine at another version says both, and gives the whole command (%s)', async (lang, line, label) => {
  const previous = i18n.language
  const writeText = vi.fn()
  vi.stubGlobal('navigator', { ...navigator, clipboard: { writeText } })
  const said = () => card('far').querySelector('[data-machine-head] p')!.textContent
  const button = () => [...card('far').querySelectorAll('button')].find(b => b.textContent === label)
  try {
    await i18n.changeLanguage(lang)
    svc.pack = { dir: '/home/me/workriver', version: '0.2.0' }
    svc.details = { version: '0.1.0', connected: true, ever_connected: true, ssh: 'me@always-on.example' }
    await show()
    expect(said()).toBe(line)
    await act(async () => button()!.click())
    expect(writeText.mock.lastCall![0]).toBe(
      "mkdir -p -m 700 ~/workriver && ssh me@always-on.example 'tar cz -C /home/me/workriver 0.2.0' | tar xz -C ~/workriver && ~/workriver/0.2.0/install.sh",
    )
    // One that does not say its ssh name: the versions alone.
    svc.details = { ...svc.details, ssh: undefined }
    await show()
    expect([said(), button()]).toEqual([line, undefined])
    // The same version, or in development: nothing of it.
    svc.details = { ...svc.details, version: '0.2.0', ssh: 'me@always-on.example' }
    await show()
    expect([said()!.includes('0.1.0'), said()!.split('0.2.0').length, button()]).toEqual([false, 2, undefined])
    svc.details = { ...svc.details, version: '0.1.0' }
    svc.pack = undefined
    await show()
    expect([said()!.includes('0.2.0'), button()]).toEqual([false, undefined])
  } finally {
    vi.unstubAllGlobals()
    await i18n.changeLanguage(previous)
  }
})

it('from the installer’s package the machine added gets the whole command, with the name typed', async () => {
  svc.pack = { dir: '/home/me/workriver', version: '0.2.0' }
  await show()
  await act(async () => host.querySelector<HTMLButtonElement>('[data-add-machine]')!.click())
  await fill('mine', 'me@always-on.example')
  await act(async () => document.querySelector<HTMLFormElement>('[role="dialog"] form')!.requestSubmit())
  const made = host.querySelector<HTMLElement>('[data-made]')!
  expect(made.querySelector('code')!.textContent).toBe(joinCommand(made.dataset.made!, '/case/data/api.sock', svc.pack, 'me@always-on.example'))
  expect(made.textContent).toContain('Paste this into a terminal on that machine.')
  // It joined by another name: both places give that one.
  svc.more = [{ ...far, id: made.dataset.made!, name: 'mine', ssh: 'lab-b' }]
  const writeText = vi.fn()
  vi.stubGlobal('navigator', { ...navigator, clipboard: { writeText } })
  try {
    await show()
    await act(async () => made.querySelector('button')!.click())
    await act(async () => card(made.dataset.made!).querySelector<HTMLButtonElement>('button[aria-haspopup]')!.click())
    await act(async () => document.querySelector<HTMLButtonElement>('[role="dialog"] button')!.click())
    const whole = joinCommand(made.dataset.made!, '/case/data/api.sock', svc.pack, 'lab-b')
    expect(writeText.mock.calls).toEqual([[whole], [whole]])
    expect(made.querySelector('code')!.textContent).toBe(whole)
  } finally {
    vi.unstubAllGlobals()
  }
})

it('the command that joins is one word of a shell for each thing it says, whatever the path', () => {
  const socket = `/it's "$HOME" \`x\` \\n!/api.sock`
  const said = execFileSync('/bin/sh', ['-c', `workriver() { printf '%s\\0' "$@"; }; ${joinCommand('far', socket)}`], { env: { HOME: '/home/me' }, encoding: 'utf8' })
  const words = said.split('\0').slice(0, -1)
  expect(words.slice(0, -1)).toEqual(['init', '--data', '/home/me/workriver-data', '--ssh', 'always-on', '--join'])
  expect(JSON.parse(words.at(-1)!)).toEqual({ machine_id: 'far', socket })
})

it('checks only the chosen program, draws its version as text and invalidates the result on edit', async () => {
  const { harnesses } = await import('../api/calls')
  await show()
  const add = card('here').querySelector<HTMLButtonElement>('[data-add-harness]')
  expect(add).not.toBeNull()
  await act(async () => add!.click())
  expect(harnesses).not.toHaveBeenCalled()
  const dialog = document.querySelector<HTMLElement>('[role="dialog"]')!
  await act(async () => dialog.querySelector<HTMLInputElement>('input[value="claude"]')!.click())
  expect(harnesses).toHaveBeenCalledWith('here', { programs: [{ harness: 'claude' }] })
  expect(dialog.textContent).toContain('2.1.340⟨U+202E⟩<i>text</i>')
  const confirm = dialog.querySelector<HTMLButtonElement>('[data-confirm]')!
  expect(confirm.disabled).toBe(false)
  const field = dialog.querySelector<HTMLInputElement>('[data-path="claude"]')!
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(field, '/new/claude')
    field.dispatchEvent(new Event('input', { bubbles: true }))
  })
  expect(confirm.disabled).toBe(true)
  expect(dialog.textContent).not.toContain('2.1.340')
  expect(harnesses).toHaveBeenCalledTimes(1)
})

it('a found path with signs that nobody sees: shown by their marks, and what is sent after an edit is the path, not its marks', async () => {
  const { harnesses } = await import('../api/calls')
  const at = (path: string) => ({ request: 'one', machine: 'here', programs: [{ harness: 'claude', path, version: null, reason: 'not_found' }] }) as never
  // A path that is written with the letters of a mark is that path.
  for (const path of [...Array<string>(3).fill('/opt/a\u202eb\u00a0c/claude'), '/opt/⟨U+202E⟩/claude', '']) vi.mocked(harnesses).mockResolvedValueOnce(at(path))
  await show()
  await act(async () => card('here').querySelector<HTMLButtonElement>('[data-add-harness]')!.click())
  const dialog = document.querySelector<HTMLElement>('[role="dialog"]')!
  await act(async () => dialog.querySelector<HTMLInputElement>('input[value="claude"]')!.click())
  const field = dialog.querySelector<HTMLInputElement>('[data-path="claude"]')!
  const edit = (change: (v: string) => string) => act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(field, change(field.value))
    field.dispatchEvent(new Event('input', { bubbles: true }))
  })
  const sent = async () => {
    await act(async () => dialog.querySelector<HTMLButtonElement>('[data-check]')!.click())
    return (vi.mocked(harnesses).mock.lastCall![1] as { programs: { path: string }[] }).programs[0]!.path
  }
  expect(field.value).toBe('/opt/a⟨U+202E⟩b⟨U+00A0⟩c/claude')
  await edit(v => `${v}-2`)
  expect(field.value).toBe('/opt/a⟨U+202E⟩b⟨U+00A0⟩c/claude-2')
  await edit(v => v.replace('/opt', '/usr'))
  expect(await sent()).toBe('/usr/a\u202eb\u00a0c/claude-2')
  // The end of a mark taken away takes its sign with it; one that is typed or pasted is shown by its mark.
  await edit(v => v.replace('⟨U+202E⟩', '⟨U+202E'))
  expect(field.value).toBe('/opt/ab⟨U+00A0⟩c/claude')
  await edit(v => v.replace('/ab', '/a\u200bb'))
  expect(field.value).toBe('/opt/a⟨U+200B⟩b⟨U+00A0⟩c/claude')
  expect(await sent()).toBe('/opt/a\u200bb\u00a0c/claude')
  await edit(() => '/x')
  await sent()
  await edit(v => `${v}!`)
  expect(await sent()).toBe('/opt/⟨U+202E⟩/claude!')
})

it('closes the dialog when the machine answers that the program was added', async () => {
  const { harnesses } = await import('../api/calls')
  await show()
  await act(async () => card('here').querySelector<HTMLButtonElement>('[data-add-harness]')!.click())
  const dialog = document.querySelector<HTMLElement>('[role="dialog"]')!
  await act(async () => dialog.querySelector<HTMLInputElement>('input[value="claude"]')!.click())
  vi.mocked(harnesses).mockResolvedValueOnce('added')
  await act(async () => dialog.querySelector<HTMLButtonElement>('[data-confirm]')!.click())
  expect(harnesses).toHaveBeenLastCalledWith('here', { confirm: 'check' })
  expect(dialog.isConnected).toBe(false)
})

it('editing a missing path keeps the other program visible without confirming the old result', async () => {
  const { harnesses } = await import('../api/calls')
  vi.mocked(harnesses).mockResolvedValueOnce({ request: 'one', machine: 'here', programs: [
    { harness: 'claude', path: '/bin/claude', version: '2.1.340', reason: null },
  ] }).mockResolvedValueOnce({ request: 'two', machine: 'here', programs: [
    { harness: 'claude', path: '/bin/claude', version: '2.1.340', reason: null },
    { harness: 'codex', path: null, version: null, reason: 'not_found' },
  ] })
  await show()
  await act(async () => card('here').querySelector<HTMLButtonElement>('[data-add-harness]')!.click())
  const dialog = document.querySelector<HTMLElement>('[role="dialog"]')!
  for (const box of dialog.querySelectorAll<HTMLInputElement>('[type=checkbox]')) await act(async () => box.click())
  const field = dialog.querySelector<HTMLInputElement>('[data-path="codex"]')!
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(field, '/bin/codex')
    field.dispatchEvent(new Event('input', { bubbles: true }))
  })
  expect(dialog.querySelector<HTMLInputElement>('[data-path="claude"]')!.value).toBe('/bin/claude')
  expect(dialog.textContent).toContain('2.1.340')
  expect(dialog.querySelector<HTMLButtonElement>('[data-confirm]')!.disabled).toBe(true)
})

it.each([
  ['en', 'not connected'],
  ['zh-CN', '没连上'],
  ['ja', '未接続'],
])('shows a previously connected machine as offline without inventing a cut time (%s)', async (lang, offline) => {
  const previous = i18n.language
  try {
    await i18n.changeLanguage(lang)
    svc.details = { ever_connected: true, heard_at_ms: null }
    await show()
    expect(card('far').querySelector('p')!.textContent).toBe(offline)
  } finally {
    await act(async () => void (await i18n.changeLanguage(previous)))
  }
})

it('shows a live connection even with a recorded time', async () => {
  svc.details = { connected: true, ever_connected: true }
  await show()
  expect(card('far').querySelector('p')!.textContent).toBe('connected')
})

it.each([
  ['en', 'not connected yet'],
  ['ja', 'まだ接続されていません'],
])('shows a machine awaiting its first connection even without an added time (%s)', async (lang, awaiting) => {
  const previous = i18n.language
  try {
    await i18n.changeLanguage(lang)
    svc.details = { heard_at_ms: null }
    await show()
    expect(card('far').querySelector('p')!.textContent).toBe(awaiting)
  } finally {
    await act(async () => void (await i18n.changeLanguage(previous)))
  }
})

it.each([
  ['en', 'This machine was removed.', 'We can’t confirm whether these processes ended.'],
  ['zh-CN', '这台机器已移除。', '无法确认这些进程是否结束。'],
  ['ja', 'このマシンは削除されました。', '終了したかどうか確認できません。'],
])('a removed machine is read no more, and says which processes nobody can tell of (%s)', async (lang, removed, unknown) => {
  const previous = i18n.language
  const { load } = await import('../api/calls')
  vi.mocked(load).mockClear()
  try {
    await i18n.changeLanguage(lang)
    svc.details = {
      state: 'removed', ever_connected: true,
      unanswered: [{ id: 's1', machine: 'far', processes: [{ ...proc(41, 'a1'), machine: 'far' }], progress: 'accepted', report: null, word: 'cannot_be_confirmed' }],
    }
    await show('far')
    expect(card('far').textContent).toContain(removed)
    expect(card('far').querySelector('[data-sweeps]')!.textContent).toContain(unknown)
    expect(card('far').querySelector('[data-sweeps] [data-pid="41"]')).not.toBeNull()
    expect([svc.processReads, vi.mocked(load).mock.calls.length]).toEqual([0, 0])
    expect(card('far').querySelector('[data-failed]')).toBeNull()
  } finally {
    await act(async () => void (await i18n.changeLanguage(previous)))
  }
})

it('heard_lifecycle distinguishes first contact from a cut and removal', async () => {
  await show()
  expect(card('here').textContent).toContain('Machine service 1.2')
  expect(card('here').textContent).toContain('connected')
  expect(card('far').textContent).toContain('not connected yet')
  expect(card('far').textContent).toContain('Added ')
  svc.details = { ever_connected: true }
  await show('far')
  expect(card('far').textContent).toContain('cut off since')
  expect(card('far').textContent).toContain('Cut off for')
  svc.details = { state: 'removed', connected: true, ever_connected: true }
  await show('far')
  expect(card('far').textContent).toContain('This machine was removed.')
  expect(card('far').textContent).not.toContain('connected')
})

it.each([
  ['en', 'another mark for command 71', 'this id belongs to another data directory'],
  ['zh-CN', '第 71 条命令的记号不同', '这个编号属于另一个数据目录'],
  ['ja', 'コマンド 71 の印が異なります', 'この ID は別のデータディレクトリに属しています'],
])('refusals_are_independent (%s)', async (lang, command, connection) => {
  const previous = i18n.language
  try {
    await i18n.changeLanguage(lang)
    const at_ms = 1700000000000
    svc.details = {
      ever_connected: true, heard_at_ms: null, version: '1.2',
      connection_refused: { at_ms, reason: { kind: 'invalid', code: 'projects.other_table', params: {}, message: 'unused' } },
      command_refused: { at_ms, reason: { kind: 'invalid', code: 'link.command_mark', params: { n: '71' }, message: 'unused' } },
    }
    await show('far')
    expect(card('far').textContent).toContain(connection)
    expect(card('far').textContent).toContain(command)
    expect(card('far').textContent).not.toContain('unused')
  } finally {
    await act(async () => void (await i18n.changeLanguage(previous)))
  }
})

it('refusals_are_independent shows an unknown reason and code as plain text', async () => {
  svc.details = { connection_refused: { at_ms: 1, reason: { kind: 'invalid', code: 'future.why', params: {}, message: `<i data-unsafe>${RLO}reason</i>` } } }
  await show('far')
  expect(card('far').textContent).toContain('future.why')
  expect(card('far').textContent).toContain('<i data-unsafe>⟨U+202E⟩reason</i>')
  expect(card('far').querySelector('[data-unsafe]')).toBeNull()
})

it.each([
  ['en', 'Remove harness', 'This won’t uninstall it or stop agents already using it.'],
  ['zh-CN', '去掉 harness', '程序不会卸载，已经使用它的 agent 会继续运行。'],
  ['ja', 'ハーネスを外す', 'プログラムはアンインストールされず、使用中の agent は動作を続けます。'],
])('remove_one_harness asks once for the program on this machine (%s)', async (lang, label, effect) => {
  const previous = i18n.language
  const { removeHarness } = await import('../api/calls')
  vi.mocked(removeHarness).mockClear()
  try {
    await i18n.changeLanguage(lang)
    await show()
    const row = card('here').querySelector('[data-harness="codex"]')!
    const button = row.querySelector('button')
    expect(button?.textContent).toBe(label)
    await act(async () => button!.click())
    const dialog = () => document.querySelector('[role="dialog"]')!
    expect(dialog().textContent).toContain(effect)
    expect(dialog().textContent).toContain('desk ⟨U+202E⟩top')
    expect(dialog().textContent).toContain('codex')
    expect(removeHarness).not.toHaveBeenCalled()
    await act(async () => dialog().querySelector<HTMLButtonElement>('form button[type="button"]')!.click())
    expect(removeHarness).not.toHaveBeenCalled()
    await act(async () => button!.click())
    await act(async () => dialog().querySelector<HTMLButtonElement>('button[type="submit"]')!.click())
    expect(removeHarness).toHaveBeenCalledTimes(1)
    expect(removeHarness).toHaveBeenCalledWith('here', 'codex')
    expect(dialog()).toBeNull()
  } finally {
    await act(async () => void (await i18n.changeLanguage(previous)))
  }
})

it('remove_one_harness: a row removed elsewhere is inert, and its open question sends nothing', async () => {
  const { removeHarness } = await import('../api/calls')
  vi.mocked(removeHarness).mockClear()
  svc.details = { harnesses: here.harnesses }
  await show('far')
  const remove = () => card('far').querySelector<HTMLButtonElement>('[data-harness="codex"] [data-act="removeHarness"]')
  await act(async () => remove()!.click())
  svc.details = { harnesses: [here.harnesses[1]!] }
  await show('far')
  const dialog = () => document.querySelector('[role="dialog"]')
  expect(dialog()!.querySelector<HTMLButtonElement>('button[type="submit"]')!.disabled).toBe(true)
  expect(dialog()!.querySelector('[data-invalid]')!.textContent).not.toBe('')
  await act(async () => void dialog()!.querySelector('form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })))
  expect(removeHarness).not.toHaveBeenCalled()
  svc.details = { harnesses: here.harnesses, state: 'removed' }
  await show('far')
  expect(dialog()!.querySelector('[data-invalid]')!.textContent).toBe('This machine was removed.')
  await act(async () => dialog()!.querySelector<HTMLButtonElement>('form button[type="button"]')!.click())
  await act(async () => void document.activeElement?.dispatchEvent(new FocusEvent('focusout', { bubbles: true })))
  expect(remove()).toBeNull()
})

it("remove_one_harness: a refusal is shown where it was asked, and the reader's own only once it is done", async () => {
  const { removeHarness } = await import('../api/calls')
  let refuse!: (e: unknown) => void
  vi.mocked(removeHarness).mockImplementationOnce(() => new Promise((_, no) => (refuse = no)))
  svc.details = { harnesses: here.harnesses }
  await show('far')
  await act(async () => card('far').querySelector<HTMLButtonElement>('[data-harness="codex"] [data-act="removeHarness"]')!.click())
  await act(async () => document.querySelector<HTMLButtonElement>('[role="dialog"] button[type="submit"]')!.click())
  // Removed elsewhere while its own answer is on its way.
  svc.details = { harnesses: [here.harnesses[1]!] }
  await show('far')
  await act(async () => refuse(new Refused(422, { kind: 'refused', code: 'made.up', params: {}, message: 'made up' })))
  expect(document.querySelector('[role="dialog"]')!.textContent).toContain('made up')
  expect(card('far').querySelector('[data-harness="codex"]')).not.toBeNull()
  expect(card('far').querySelector('[data-act="redraw"]')).not.toBeNull()
})

it('a harness the reader adds that is there already does not redraw the list at a later change that is not theirs', async () => {
  const { harnesses } = await import('../api/calls')
  svc.details = { harnesses: here.harnesses }
  await show('far')
  const click = (sel: string) => act(async () => document.querySelector<HTMLElement>(sel)!.click())
  await act(async () => card('far').querySelector<HTMLElement>('[data-add-harness]')!.click())
  await click('[role="dialog"] input[value="claude"]')
  vi.mocked(harnesses).mockResolvedValueOnce('added' as never)
  await click('[role="dialog"] [data-confirm]')
  expect(document.querySelector('[role="dialog"]')).toBeNull()
  svc.details = { harnesses: [here.harnesses[0]!] }
  await show('far')
  expect(card('far').querySelectorAll('[data-harness]')).toHaveLength(2)
  expect(card('far').querySelector('[data-act="redraw"]')!.textContent).toBe('list changed (1): redraw')
})

it('remove_one_harness keeps the row and its open question when another reading has it no more; the reader redraws', async () => {
  const { removeHarness } = await import('../api/calls')
  vi.mocked(removeHarness).mockClear()
  svc.details = { harnesses: here.harnesses, sign_in: [{ harness: 'codex', agents: 1, since_ms: 1 }] } as Partial<Machine>
  await show('far')
  const c = card('far')
  await act(async () => c.querySelector<HTMLButtonElement>('[data-harness="codex"] button')!.click())
  svc.details.harnesses = []
  await show('far')
  expect(document.querySelector('[role="dialog"]')).not.toBeNull()
  expect(c.querySelectorAll('[data-harness]')).toHaveLength(2)
  await act(async () => document.querySelector<HTMLButtonElement>('[role="dialog"] form button[type="button"]')!.click())
  await act(async () => c.querySelector<HTMLButtonElement>('[data-act="redraw"]')!.click())
  expect(c.querySelector('[data-harness]')).toBeNull()
  // Its expired sign-in is still said, in the card's first part.
  expect(c.querySelector('[data-sign-in="codex"]')!.textContent).toContain('codex')
  expect(removeHarness).not.toHaveBeenCalled()
  svc.details = { harnesses: here.harnesses, state: 'removed' }
  await show('far')
  expect(c.querySelector('[data-harness] [data-act="removeHarness"]')).toBeNull()
})
