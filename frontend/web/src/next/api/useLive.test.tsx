// A view's read without an answer (page.md 11): what it shows stays, and it is read again.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { Unreachable } from './client'
import { Live } from './live'
import { RETRY_MS } from './stream'
import { LiveContext, useLive } from './useLive'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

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
