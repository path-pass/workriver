// The lines of a change of a project's rules (page.md 4): every line of both texts, none
// folded, each side through visibleStrict.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it } from 'vitest'
import { Changes } from './Changes'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

let host: HTMLElement
let root: Root
beforeEach(() => {
  host = document.createElement('div')
  root = createRoot(host)
})
afterEach(() => act(() => root.unmount()))

/** Each line as it is drawn: its mark and its text. */
const lines = (from: string, to: string) => {
  act(() => root.render(<Changes from={from} to={to} />))
  return [...host.querySelectorAll('[data-line]')].map(l => l.textContent)
}

it('draws every line of both texts, the kept ones too', () => {
  const kept = Array.from({ length: 300 }, (_, k) => `line ${k}`)
  expect(lines([...kept, 'old'].join('\n'), [...kept, 'new', '', 'more'].join('\n'))).toEqual([...kept.map(l => ` ${l}`), '-old', '+new', '+', '+more'])
})

it('a line added after the last one leaves that one as it was', () => {
  expect(lines('one', 'one\ntwo')).toEqual([' one', '+two'])
})

it('an empty text has no line', () => {
  expect(lines('', 'one')).toEqual(['+one'])
  expect(lines('one', '')).toEqual(['-one'])
})

it('marks a joiner inside a pictograph, which a rule about a path may turn on', () => {
  expect(lines('cat ©®', 'cat ©\u200d®')).toEqual(['-cat ©®', '+cat ©⟨U+200D⟩®'])
  expect(lines('cat ©\u200d®\nrm ©\u200d®', 'cat ©\u200d®\nrm ©®')).toEqual([' cat ©⟨U+200D⟩®', '-rm ©⟨U+200D⟩®', '+rm ©®'])
})

// Comparing takes the square of what differs, so it ends at a limit (2000; these differ by 2004).
// That it ended shows without a clock: the line both texts have is drawn in each, where a whole
// comparison would keep it once.
it('two texts too far apart to compare are drawn whole, the one and then the other', () => {
  const side = (c: string) => [...Array<string>(501).fill(c), 'kept', ...Array<string>(501).fill(c)]
  expect(lines(side('a').join('\n'), side('b').join('\n'))).toEqual([...side('a').map(l => `-${l}`), ...side('b').map(l => `+${l}`)])
})
