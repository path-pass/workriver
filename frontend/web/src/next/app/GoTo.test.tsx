// "Go to" by the keyboard (page.md 13): the arrows move, Enter goes, Esc closes; a key that
// belongs to an input method does none of them.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { Live } from '../api/live'
import { LiveContext } from '../api/useLive'
import { GoTo } from './GoTo'
;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const went = vi.hoisted(() => [] as unknown[])
vi.mock('./route', () => ({ go: (a: unknown) => void went.push(a) }))
vi.mock('../api/calls', () => ({
  projects: async () => ({ items: [{ id: 'p', title: 'harbor' }] }),
  sidebar: async () => ({ items: [{ id: 'i1', project: 'p', no: 14, title: 'offline' }, { id: 'i2', project: 'p', no: 15, title: '安排' }] }),
}))

let host: HTMLDivElement, root: Root, open: boolean
beforeEach(async () => {
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  open = true
  went.length = 0
  const live = new Live({ hidden: () => false }, () => 0)
  await act(async () => root.render(<LiveContext.Provider value={live}><GoTo open onOpenChange={o => (open = o)} /></LiveContext.Provider>))
  await vi.waitFor(() => expect(document.querySelectorAll('[role="option"]')).toHaveLength(3))
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})
const on = () => document.querySelector('[role="option"][aria-selected="true"]')!.textContent
const key = (k: string, o: KeyboardEventInit = {}) =>
  act(async () => void document.querySelector('[role="dialog"] input')!.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...o })))

it('the arrows move, and Enter goes to the one they stand on', async () => {
  await key('ArrowDown')
  await key('ArrowDown')
  await key('ArrowUp')
  expect(on()).toBe('i14offline')
  await key('Enter')
  expect(went).toEqual([{ kind: 'intent', project: 'p', intent: 'i1' }])
  expect(open).toBe(false)
})

it('Esc closes it', async () => {
  await key('Escape')
  expect(open).toBe(false)
})

// While it composes, and the key that ends it in WebKit: `isComposing` false by then, `keyCode` 229.
describe.each([['composing', { isComposing: true }], ['ending its composition in WebKit', { keyCode: 229 }]])('a key of an input method, %s', (_, its) => {
  it('neither moves, goes nor closes', async () => {
    await key('ArrowDown')
    for (const k of ['ArrowDown', 'ArrowUp', 'Enter', 'Escape']) {
      await key(k, its)
      expect(on(), k).toBe('i14offline')
      expect(open, k).toBe(true)
    }
    expect(went).toEqual([])
  })
})
