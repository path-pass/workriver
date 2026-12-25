// A view's read without an answer (page.md 11): what it shows stays, and it is read again.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { projectLevel } from '../projects/sources'
import { Refused, Unreachable } from './client'
import { Live } from './live'
import { RETRY_MS } from './stream'
import { LiveContext, useLive } from './useLive'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

// The parts of a project's read, which asks three requests at once (projects/sources.ts).
const parts = vi.hoisted(() => ({ project: vi.fn(), sidebar: vi.fn(), machines: vi.fn() }))
vi.mock('./calls', () => parts)

let root: Root, host: HTMLDivElement
let answer: () => string
const live = () => {
  const l = new Live({ hidden: () => false }, () => 0)
  l.first()
  return l
}
function View() {
  const read = useLive('v', ['work'], async () => answer())
  return <p>{read.data ?? (read.error === undefined ? 'nothing yet' : 'failed')}</p>
}
const show = (l: Live) => act(async () => root.render(<LiveContext.Provider value={l}><View /></LiveContext.Provider>))
const wait = (ms: number) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)))
const down = () => {
  throw new Unreachable()
}

beforeEach(() => {
  vi.useFakeTimers()
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
  vi.useRealTimers()
})

it('keeps what it shows, and shows the new answer with no notice', async () => {
  const l = live()
  answer = () => 'one'
  await show(l)
  await wait(1000)
  answer = down
  l.notice({ kinds: ['work'] })
  await wait(0)
  expect(host.textContent).toBe('one')
  answer = () => 'two'
  await wait(RETRY_MS[0])
  expect(host.textContent).toBe('two')
})

it('with nothing shown yet says that it failed, until it is answered', async () => {
  answer = down
  await show(live())
  expect(host.textContent).toBe('failed')
  answer = () => 'one'
  await wait(RETRY_MS[0])
  expect(host.textContent).toBe('one')
})

describe('a read made of several requests', () => {
  const refusal = new Refused(503, { kind: 'unavailable', code: 'store.busy', params: {}, message: 'busy' })
  const late = <T,>(ms: number, end: () => T) => new Promise<T>((resolve, reject) => setTimeout(() => {
    try {
      resolve(end())
    } catch (e) {
      reject(e)
    }
  }, ms))
  function Project() {
    const read = useLive('p', ['work'], () => projectLevel('p'))
    return <p>{read.data?.project.title ?? (read.error === undefined ? 'nothing yet' : read.error === refusal ? 'refused' : 'failed')}</p>
  }
  const open = () => {
    const l = new Live({ hidden: () => false }, () => 0)
    l.connection = { connected: true, lastChange: null }
    return act(async () => root.render(<LiveContext.Provider value={l}><Project /></LiveContext.Provider>))
  }
  const asked = () => [parts.project, parts.sidebar, parts.machines].map(f => f.mock.calls.length)
  beforeEach(() => {
    for (const f of Object.values(parts)) f.mockReset()
    parts.project.mockImplementation(async () => ({ project: { title: 'one' }, manager: {} }))
    parts.sidebar.mockImplementation(async () => ({ items: [], ended: 0, others_need: 0 }))
    parts.machines.mockImplementation(async () => ({ items: [] }))
  })

  it('has ended only when all of them have, and a refusal among them is its answer', async () => {
    parts.machines.mockImplementation(async () => down())
    parts.sidebar.mockImplementation(() => late(500, () => {
      throw refusal
    }))
    await open()
    await wait(499)
    expect(asked()).toEqual([1, 1, 1])
    await wait(1)
    expect(host.textContent).toBe('refused')
    await wait(20_000)
    expect(asked()).toEqual([1, 1, 1])
  })

  it('is made again after a slow answer, not beside it, when another part got none', async () => {
    parts.machines.mockImplementationOnce(async () => down())
    parts.sidebar.mockImplementationOnce(() => late(500, () => ({ items: [], ended: 0, others_need: 0 })))
    await open()
    await wait(500 + RETRY_MS[0] - 1)
    expect(asked()).toEqual([1, 1, 1])
    await wait(1)
    expect(asked()).toEqual([2, 2, 2])
    expect(host.textContent).toBe('one')
  })

  it('is made again when none of them got an answer', async () => {
    for (const f of Object.values(parts)) f.mockImplementationOnce(async () => down())
    await open()
    expect(host.textContent).toBe('failed')
    await wait(RETRY_MS[0])
    expect(host.textContent).toBe('one')
    expect(asked()).toEqual([2, 2, 2])
  })
})
