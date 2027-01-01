// The waiting list (page.md 5.3): "take back" is what the service says of each row (said's
// rule, given with it): the button where it is offered, the words where it was asked or came too
// late, nothing where it is not the user's.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { Live } from '../../api/live'
import type { Agent, WaitingItem } from '../../api/wire'
import { Refused } from '../../api/client'
import { LiveContext } from '../../api/useLive'
import { Waiting } from './Waiting'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const svc = vi.hoisted(() => ({ items: [] as unknown[] }))
vi.mock('../../api/calls', () => ({ waiting: async () => svc.items }))

const agent = { id: 'a1', waits: { held: null, waiting: 4 } } as Agent
const item = (id: string, take_back: WaitingItem['take_back'], more: Partial<WaitingItem> = {}): WaitingItem => ({
  id, kind: 'message', sender: 'human', state: 'waiting', message: id, first_line: `line ${id}`, generation: null, turn: null, created_at: new Date().toISOString(), begun_at: null, take_back, ...more,
})

let root: Root, host: HTMLDivElement
beforeEach(() => {
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

describe('the waiting list', () => {
  it("draws each row's take-back as the service gives it", async () => {
    svc.items = [item('m1', 'offered'), item('m2', 'asked'), item('m3', 'too_late', { state: 'begun' }), item('m4', null, { sender: 'agent-1' })]
    await act(async () =>
      root.render(
        <LiveContext.Provider value={new Live({ hidden: () => false }, () => 0)}>
          <Waiting agent={agent} open onOpen={() => {}} nameOf={x => x} onMessage={async () => {}} />
        </LiveContext.Provider>,
      ),
    )
    const row = (id: string) => host.querySelector(`li[data-wait-of="${id}"]`)!
    expect(row('m1').querySelector('[data-act="takeBack"]')).not.toBeNull()
    expect(row('m2').textContent).toContain('take-back asked')
    expect(row('m3').textContent).toContain('came too late')
    expect(host.querySelectorAll('[data-act="takeBack"]')).toHaveLength(1)
    expect(row('m4').querySelector('[data-take-back]')).toBeNull()
  })
  it("says workriver's notice of an agent by its kind, the agent by its name", async () => {
    svc.items = [item('m1', null, { sender: 'workriver', first_line: 'the English of it', notice: { agent: 'a9', event: { kind: 'stopped', why: { kind: 'process_gone' } } } })]
    await act(async () =>
      root.render(
        <LiveContext.Provider value={new Live({ hidden: () => false }, () => 0)}>
          <Waiting agent={agent} open onOpen={() => {}} nameOf={x => (x === 'a9' ? 'worker-2' : x)} onMessage={async () => {}} />
        </LiveContext.Provider>,
      ),
    )
    expect(host.querySelector('li')!.textContent).toContain('Agent worker-2 stopped: its process is gone.')
  })
  it('a message that cannot be opened says why in its row, and the row can be tried again', async () => {
    svc.items = [item('m1', null), item('m2', null)]
    let refusing = true
    const asked: string[] = []
    const open = async (m: string) => {
      asked.push(m)
      if (refusing) throw new Refused(404, { kind: 'missing', code: 'chat.not_found', params: {}, message: 'no such message' })
    }
    await act(async () =>
      root.render(
        <LiveContext.Provider value={new Live({ hidden: () => false }, () => 0)}>
          <Waiting agent={agent} open onOpen={() => {}} nameOf={x => x} onMessage={open} />
        </LiveContext.Provider>,
      ),
    )
    const row = (id: string) => host.querySelector(`li[data-wait-of="${id}"]`)!
    await act(async () => row('m1').querySelector('button')!.click())
    expect([row('m1').querySelector('[role="alert"]') !== null, row('m2').querySelector('[role="alert"]')]).toEqual([true, null])
    refusing = false
    await act(async () => row('m1').querySelector('button')!.click())
    expect(row('m1').querySelector('[role="alert"]')).toBeNull()
    expect(asked).toEqual(['m1', 'm1'])
  })
})
