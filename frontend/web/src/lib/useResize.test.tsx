// The draggable edge, as the task panel under the flow uses it (next/intents/Flow.tsx): at its
// top, so up makes it taller. With no height set the panel sizes itself; a drag or a key sets
// one, between the least and the most, and it is remembered; double-click goes back to sizing
// itself.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { useResize } from './useResize'

const KEY = 'test.height', VAR = '--test-h'
let seen = 0
// What bounds the panel; it can change between renders without one.
let viewport = 800

function Panel({ auto = 300 }: { auto?: number }) {
  const size = useResize({ key: KEY, variable: VAR, min: 160, max: () => viewport, edge: 'top' })
  seen = size.size
  return (
    <div id="panel" ref={el => { if (el) Object.defineProperty(el, 'offsetHeight', { configurable: true, get: () => auto }) }}>
      <div id="edge" {...size.handle} />
    </div>
  )
}

let root: Root, host: HTMLDivElement
const edge = () => host.querySelector<HTMLElement>('#edge')!
const shown = () => document.documentElement.style.getPropertyValue(VAR)
const show = (auto?: number) => act(() => root.render(<Panel auto={auto} />))
const pointer = (type: string, y: number) => act(() => { edge().dispatchEvent(new PointerEvent(type, { bubbles: true, button: 0, clientY: y, pointerId: 1 })) })
const key = (k: string) => act(() => { edge().dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: k })) })

beforeEach(() => {
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  // happy-dom has no pointer capture to speak of.
  HTMLElement.prototype.setPointerCapture = () => {}
})
afterEach(() => {
  viewport = 800
  act(() => root.unmount())
  host.remove()
  localStorage.clear()
  document.documentElement.style.removeProperty(VAR)
})

describe('a height the user drags', () => {
  it('is automatic until set: nothing remembered, no height imposed', () => {
    show()
    expect(seen).toBe(0)
    expect(shown()).toBe('')
    expect(edge().getAttribute('aria-orientation')).toBe('horizontal')
  })

  it('starts a drag from the height the panel has, follows it up, and is remembered', () => {
    show(300)
    pointer('pointerdown', 500)
    pointer('pointermove', 380)
    expect(shown()).toBe('420px')
    pointer('pointerup', 380)
    expect(seen).toBe(420)
    expect(localStorage.getItem(KEY)).toBe('420')
  })

  it('stays between the least and the most', () => {
    show(300)
    pointer('pointerdown', 500)
    pointer('pointermove', 900)
    expect(shown()).toBe('160px')
    pointer('pointermove', -4000)
    pointer('pointerup', -4000)
    expect(seen).toBe(800)
  })

  it('moves with the arrow keys from the automatic height, Home and End to the ends', () => {
    show(300)
    key('ArrowUp')
    expect(seen).toBe(316)
    key('ArrowDown')
    key('ArrowDown')
    expect(seen).toBe(284)
    key('End')
    expect(seen).toBe(800)
    key('Home')
    expect(seen).toBe(160)
  })

  it('comes back after a reload, clamped to the most', () => {
    localStorage.setItem(KEY, '5000')
    show()
    expect(seen).toBe(800)
    expect(shown()).toBe('800px')
  })

  it('goes back to automatic on a double-click, and forgets the height', () => {
    localStorage.setItem(KEY, '400')
    show()
    expect(shown()).toBe('400px')
    act(() => { edge().dispatchEvent(new MouseEvent('dblclick', { bubbles: true })) })
    expect(seen).toBe(0)
    expect(shown()).toBe('')
    expect(localStorage.getItem(KEY)).toBeNull()
  })

  it('keeps automatic after a click that does not move', () => {
    show(630)
    pointer('pointerdown', 500)
    pointer('pointerup', 500)
    expect(seen).toBe(0)
    expect(shown()).toBe('')
    expect(localStorage.getItem(KEY)).toBeNull()
  })

  it('keeps a height set after a click that does not move', () => {
    localStorage.setItem(KEY, '400')
    show(400)
    pointer('pointerdown', 500)
    pointer('pointermove', 500)
    pointer('pointerup', 500)
    expect(seen).toBe(400)
    expect(localStorage.getItem(KEY)).toBe('400')
  })

  it('after the window shrinks, drags from the height shown and stays within the window as it is now', () => {
    localStorage.setItem(KEY, '800')
    show(800)
    // The window shrinks to 600: CSS caps the panel there, with no new render.
    viewport = 600
    act(() => root.render(<Panel auto={600} />))
    pointer('pointerdown', 500)
    pointer('pointermove', 540)
    expect(shown()).toBe('560px')
    pointer('pointerup', 540)
    expect(seen).toBe(560)
    expect(localStorage.getItem(KEY)).toBe('560')
  })

  it('after the window shrinks, a drag up stops at the window as it is now', () => {
    localStorage.setItem(KEY, '800')
    show(600)
    viewport = 600
    pointer('pointerdown', 500)
    pointer('pointermove', 300)
    pointer('pointerup', 300)
    expect(seen).toBe(600)
  })

  it('after the window shrinks, the keys step from the height shown and End is the window as it is now', () => {
    localStorage.setItem(KEY, '800')
    show(600)
    viewport = 600
    key('ArrowDown')
    expect(seen).toBe(584)
    key('End')
    expect(seen).toBe(600)
  })

  it('steps with the keys right after a drag, from the height the panel then has', () => {
    show(300)
    pointer('pointerdown', 500)
    pointer('pointermove', 380)
    pointer('pointerup', 380)
    expect(seen).toBe(420)
    // The panel now shows the height set; the keys step from it.
    show(420)
    key('ArrowUp')
    expect(seen).toBe(436)
    key('ArrowDown')
    expect(seen).toBe(404)
  })
})
