// A view reads again on a notice of every kind of what it draws (page.md 14.3): the open
// intent draws its merge requests (merges) and offers the machines' harnesses (agents); the
// dialog that adds a project offers the harnesses too.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import type { Intent } from '../api/types'
import { Live } from '../api/live'
import { LiveContext } from '../api/useLive'
import type { Kind } from '../api/stream'
import { AddProject } from '../projects/acts'
import { Middle } from './Middle'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const read = vi.hoisted(() => ({ intent: 0, machines: 0 }))
const intent: Intent = { id: 'i', project: 'p', no: 1, title: 'one', goal: 'g', state: 'delegated', rank: 1, size: null, machine: 'm', brief: null, lead: { harness: 'h', model: null }, supersedes: null, split_from: null, close_note: null }
vi.mock('../api/calls', () => ({
  intent: async () => {
    read.intent += 1
    return { intent, team: null, lines: [], merge_requests: [] }
  },
  machines: async () => {
    read.machines += 1
    return { items: [{ id: 'm', name: 'here', state: 'active', harnesses: [] }], this: 'm' }
  },
}))
// The graph is the flow's own (its tests are flow.test.tsx); here only the intent's read.
vi.mock('../intents/Flow', () => ({ Flow: () => null }))

let root: Root, host: HTMLDivElement, live: Live
beforeEach(() => {
  vi.useFakeTimers()
  read.intent = 0
  read.machines = 0
  live = new Live({ hidden: () => false }, () => 0)
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
  vi.useRealTimers()
})

const show = (n: React.ReactNode) => act(() => root.render(<LiveContext.Provider value={live}>{n}</LiveContext.Provider>))
/** A notice of `kind`, once the interval since the last read has passed. */
const notice = async (kind: Kind) => {
  await act(() => vi.advanceTimersByTimeAsync(1000))
  live.notice({ kinds: [kind] })
  await act(() => vi.advanceTimersByTimeAsync(0))
}

describe('a view reads again on the kinds of what it draws (page.md 14.3)', () => {
  it('the_open_intent_reads_again_on_merges_and_on_agents', async () => {
    await show(<Middle address={{ kind: 'intent', project: 'p', intent: 'i' }} />)
    await act(() => vi.advanceTimersByTimeAsync(0))
    expect([read.intent, read.machines]).toEqual([1, 1])
    await notice('merges')
    expect([read.intent, read.machines]).toEqual([2, 2])
    await notice('agents')
    expect([read.intent, read.machines]).toEqual([3, 3])
  })

  it('adding_a_project_reads_the_harnesses_again_on_agents', async () => {
    await show(<AddProject open onOpenChange={() => {}} />)
    await act(() => vi.advanceTimersByTimeAsync(0))
    expect(read.machines).toBe(1)
    await notice('agents')
    expect(read.machines).toBe(2)
  })
})
