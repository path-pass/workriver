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

describe('a read the service answered with a failure (page.md 11)', () => {
  const refuse = (status: number) => () => {
    throw new Refused(status, { kind: 'broken', code: `http.${status}`, params: {}, message: 'made up' })
  }
  /** A view with a field in it, its first read answered. */
  const Form = () => {
    const read = useLive('v', ['work'], async () => answer())
    return read.data === undefined ? <p>{read.error === undefined ? 'nothing yet' : 'failed'}</p> : <label>{read.data}<input /></label>
  }
  const open = async (l: Live) => {
    await act(async () => root.render(<LiveContext.Provider value={l}><Form /></LiveContext.Provider>))
    await wait(1000)
  }
  const notice = async (l: Live) => {
    l.notice({ kinds: ['work'] })
    await wait(1000)
  }

  it('keeps what it shows, what is written in it and its focus, and tells the page; read, it shows the new answer', async () => {
    const l = live()
    answer = () => 'one'
    await open(l)
    const field = host.querySelector('input')!
    field.value = 'half a sentence'
    field.focus()
    answer = refuse(500)
    await notice(l)
    expect([host.textContent, l.failure]).toEqual(['one', expect.any(Refused)])
    expect([host.querySelector('input') === field, field.value, document.activeElement === field]).toEqual([true, 'half a sentence', true])
    answer = () => 'two'
    await act(async () => l.readAgain())
    expect([host.textContent, l.failure]).toEqual(['two', undefined])
    expect([host.querySelector('input') === field, field.value]).toEqual([true, 'half a sentence'])
  })

  it('keeps it too when the view reads other kinds since', async () => {
    const l = live()
    const Kinds = ({ kinds }: { kinds: readonly ('work' | 'chat')[] }) => <p>{useLive('v', kinds, async () => answer()).data ?? 'failed'}</p>
    const draw = (kinds: readonly ('work' | 'chat')[]) => act(async () => root.render(<LiveContext.Provider value={l}><Kinds kinds={kinds} /></LiveContext.Provider>))
    answer = () => 'one'
    await draw(['work'])
    answer = refuse(500)
    await draw(['chat'])
    await wait(1000)
    expect([host.textContent, l.failure]).toEqual(['one', expect.any(Refused)])
  })

  it.each([403, 404])('is no longer shown once it is not here (%i): the view says so itself', async status => {
    const l = live()
    answer = () => 'one'
    await open(l)
    // Also after a failure that kept it.
    answer = refuse(500)
    await notice(l)
    answer = refuse(status)
    await notice(l)
    expect([host.textContent, l.failure]).toEqual(['failed', undefined])
  })

  it('with nothing shown yet says itself that it failed', async () => {
    const l = live()
    answer = refuse(500)
    await open(l)
    expect([host.textContent, l.failure]).toEqual(['failed', undefined])
  })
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
