// Esc takes one thing away a press (page.md 13): what is on top of what is open, never two.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it } from 'vitest'
import { useEscape } from './escape'
;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

let host: HTMLDivElement, root: Root, went: string[]
beforeEach(() => {
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  went = []
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})
function Layer({ of }: { of: 'thread' | 'panel' | 'line' }) {
  useEscape(of, () => went.push(of))
  return null
}
const show = (...open: ('thread' | 'panel' | 'line')[]) => act(() => root.render(open.map(o => <Layer key={o} of={o} />)))
const press = (at: Element = document.body, repeat = false) => {
  const e = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true, repeat })
  act(() => void at.dispatchEvent(e))
}

it('the thread, then the panel, then the picked line, in whatever order they came', () => {
  show('line', 'thread', 'panel')
  press()
  expect(went).toEqual(['thread'])
  show('line', 'panel')
  press()
  show('line')
  press()
  expect(went).toEqual(['thread', 'panel', 'line'])
  show()
  press()
  expect(went).toHaveLength(3)
})

it('takes nothing from a field, under a dialog, or a press something else took', () => {
  show('panel')
  const field = document.createElement('input')
  host.append(field)
  press(field)
  const dialog = document.createElement('div')
  dialog.setAttribute('role', 'dialog')
  host.append(dialog)
  press()
  dialog.remove()
  const took = document.createElement('div')
  took.addEventListener('keydown', e => e.preventDefault())
  host.append(took)
  press(took)
  expect(went).toEqual([])
})

it('held down it is one press: its repeats close nothing', () => {
  show('panel', 'thread')
  press()
  show('panel')
  press(document.body, true)
  expect(went).toEqual(['thread'])
})

it.each(['input', 'textarea', 'select'])("in a focused %s it is the field's", tag => {
  show('panel')
  press(host.appendChild(document.createElement(tag)))
  expect(went).toEqual([])
})
