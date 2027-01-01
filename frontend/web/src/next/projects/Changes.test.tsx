// The lines of a change of a project's rules (project-rules.md 6): every line of both texts, none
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
})

it('two texts with nothing in common are still drawn whole, and soon', () => {
  const many = (c: string) => Array.from({ length: 5000 }, (_, k) => `${c}${k % 7}`).join('\n')
  const from = performance.now()
  expect(lines(many('a'), many('b'))).toHaveLength(10_000)
  expect(performance.now() - from).toBeLessThan(10_000)
})
