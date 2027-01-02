// What the primitive keeps of Radix's radios and what it does not: the focus picks only as it goes
// from one radio of the group to another.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { RadioGroup, RadioGroupItem } from './radio-group'
;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

let host: HTMLDivElement, root: Root
const pick = vi.fn()
beforeEach(() => {
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  pick.mockReset()
  act(() => root.render(
    <>
      <input />
      <RadioGroup value="" onValueChange={pick}>
        <label htmlFor="a"><RadioGroupItem id="a" value="yes" />Yes <a href="#x">why</a></label>
        <label htmlFor="b"><RadioGroupItem id="b" value="no" />No</label>
      </RadioGroup>
      <RadioGroup value="" aria-label="another"><RadioGroupItem value="other" /></RadioGroup>
    </>,
  ))
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})
const key = (type: 'keydown' | 'keyup', on: Element, k = 'ArrowDown') => act(async () => {
  on.dispatchEvent(new KeyboardEvent(type, { key: k, bubbles: true, cancelable: true }))
  await new Promise(ok => setTimeout(ok))
})
const get = (s: string) => host.querySelector<HTMLElement>(s)!

it.each([
  ['a field, by the group, as Tab goes', 'input', '[role=radiogroup]'],
  ['a field', 'input', '#a'],
  ['a link in the group', 'a', '#a'],
  ['a radio of another group', '[value=other]', '#b'],
])('an arrow held while the focus comes from %s picks nothing; pressed in the group it picks', async (_, from, to) => {
  act(() => get(from).focus())
  await key('keydown', get('input'), 'ArrowLeft')
  act(() => get(to).focus())
  const at = document.activeElement as HTMLElement
  expect(at.getAttribute('role')).toBe('radio')
  expect(pick).not.toHaveBeenCalled()
  await key('keyup', at, 'ArrowLeft')
  await key('keydown', at)
  expect(pick.mock.calls).toEqual([[at.id === 'a' ? 'no' : 'yes']])
})

it('the one that got the focus last, by its label too, is the one Tab comes back to', async () => {
  const stops = () => [...host.querySelectorAll<HTMLElement>('#a, #b')].map(r => r.tabIndex)
  act(() => void get('#b').dispatchEvent(new MouseEvent('mousedown', { bubbles: true })))
  act(() => get('#b').focus())
  expect(stops()).toEqual([-1, 0])
  act(() => get('input').focus())
  // A press on a label gives its radio the focus, and no press.
  act(() => get('#a').focus())
  expect(stops()).toEqual([0, -1])
})
