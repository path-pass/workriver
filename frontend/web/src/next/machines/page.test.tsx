// The machines (page.md 6.2): each agent of the processes by its name, drawn as text (a
// direction control shown, not obeyed: security.md "Shown as text"); the output files warned of
// by the service's total; another machine's refusal in its own words with "try again".
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Live } from '../api/live'
import { Refused } from '../api/client'
import type { Harness, Listed, Load, Machine, MachineProcesses } from '../api/types'
import { LiveContext } from '../api/useLive'
import { Machines } from './Machines'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const RLO = '‮'
const GiB = 1024 ** 3

const svc = vi.hoisted(() => ({ processes: null as unknown, refuse: null as unknown, processReads: 0 }))
vi.mock('../api/calls', () => ({
  machines: async () => ({ items: [here, far], this: 'here' }),
  machineProcesses: async () => {
    svc.processReads++
    if (svc.refuse !== null) throw svc.refuse
    return svc.processes
  },
  addMachine: async (id: string, name: string) => ({ machine: { id, name } }),
  load: async (): Promise<Load> => ({
    step_seconds: 5,
    samples: [{ at: 1, cpu: 3, mem_used: GiB, mem_total: 2 * GiB, swap_used: 0, swap_total: 0, disks: [{ path: `/home/${RLO}x`, free: GiB, total: 2 * GiB }] }],
    error: `cannot ${RLO}read`,
  }),
}))
vi.mock('../app/route', () => ({ go: () => {} }))

const harness = (over: Partial<Harness>): Harness => ({
  harness: 'codex', installed: true, path: '/bin/codex', version: '1.0', models: null, seen_at_ms: 1, passed_version: null, check_result: null, check_summary: null,
  checked_at_ms: null, quota_seen_at_ms: null, ...over,
})
const here: Machine = {
  id: 'here', name: `desk ${RLO}top`, state: 'active', sign_in: [],
  harnesses: [harness({ version: `0.1 ${RLO}beta`, path: `/opt/${RLO}codex` }), harness({ harness: 'claude', check_summary: `exit ${RLO}1`, check_result: 'failed' })],
}
const far: Machine = { id: 'far', name: `far ${RLO}away`, state: 'active', sign_in: [], harnesses: [] }
const proc = (pid: number, agent: string): Listed => ({ pid, start: 1_700_000_000_000_000, boot: 'b', found: { marker: `${agent}:1` }, agent, sidecar: false, fence: 1, command: `cmd ${pid}`, listed: 'generation' })
const processes = (over: Partial<MachineProcesses> = {}): MachineProcesses => ({
  items: [proc(1, 'a1'), proc(2, 'a2')],
  complete: true,
  files: [{ agent: 'a1', size: 6 * GiB }, { agent: 'a2', size: 6 * GiB }],
  total: 12 * GiB,
  names: { a1: `worker ${RLO}1`, a2: 'worker-2' },
  ...over,
})

let root: Root, host: HTMLDivElement
beforeEach(() => {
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

it("names each agent by the answer's names, in the groups, the files and the dialog, and warns by the total", async () => {
  await show()
  const c = card('here')
  expect(c.querySelector('[data-agent="a1"] [data-agent-name]')!.textContent).toBe('worker ⟨U+202E⟩1')
  expect(c.querySelector('[data-file="a2"]')!.textContent).toContain('worker-2')
  // No file is over 10 GiB; their total is.
  expect(c.querySelector('[data-files-large]')).not.toBeNull()
  await act(async () => c.querySelector<HTMLButtonElement>('[data-pick-all]')!.click())
  await act(async () => c.querySelector<HTMLButtonElement>('[data-act="sweep"]')!.click())
  const dialog = document.querySelector('[role="dialog"] [data-asking]')!
  expect(dialog.textContent).toContain('worker ⟨U+202E⟩1')
  expect(dialog.textContent).toContain('worker-2')
  expect(dialog.textContent).not.toContain(RLO)
})

it('warns of nothing while the total is not over 10 GiB', async () => {
  svc.processes = processes({ files: [{ agent: 'a1', size: GiB }], total: GiB })
  await show()
  expect(card('here').querySelector('[data-files-large]')).toBeNull()
})

it("says another machine's refusal in its own words, with try again", async () => {
  svc.refuse = new Refused(422, { kind: 'invalid', code: 'machine.elsewhere', params: { machine: 'far' }, message: 'elsewhere' })
  await show('far')
  const failed = card('far').querySelector('[data-machine-processes] [data-failed]')!
  expect(failed).not.toBeNull()
  const read = svc.processReads
  await act(async () => failed.querySelector('button')!.click())
  expect(svc.processReads).toBe(read + 1)
})
