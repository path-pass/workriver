// Which key presses are the page's own (page.md 13).
import { afterEach, expect, it } from 'vitest'
import { plainKey } from './keys'

afterEach(() => void (document.body.innerHTML = ''))

/** Whether the page may take `key`, pressed at the element `at` names in `html`. */
const takes = (html: string, at: string, key: string) => {
  document.body.innerHTML = html
  let took = false
  const on = (e: KeyboardEvent) => (took = plainKey(e))
  window.addEventListener('keydown', on)
  document.querySelector(at)!.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }))
  window.removeEventListener('keydown', on)
  return took
}

it('a digit typed on a list is the list’s, open or not; Esc there and a digit beside it are the page’s', () => {
  const list = '<button role="combobox">1</button><div role="listbox"><div role="option"><span>2.5</span></div></div><button id="other">x</button>'
  expect(takes(list, '[role=combobox]', '2')).toBe(false)
  expect(takes(list, '[role=option] span', '2')).toBe(false)
  expect(takes(list, '[role=combobox]', 'Escape')).toBe(true)
  expect(takes(list, '#other', '2')).toBe(true)
  expect(takes('<input>', 'input', '2')).toBe(false)
})
