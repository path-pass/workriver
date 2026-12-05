// Scenarios of react-virtuoso in a real browser, built once with the installed (patched) library
// and once with the unpatched one (e2e/virtuoso.spec.ts). Each returns what it saw.
import { createRef, type CSSProperties } from 'react'
import { flushSync } from 'react-dom'
import { createRoot } from 'react-dom/client'
import { Virtuoso, type StateSnapshot, type VirtuosoHandle, type VirtuosoProps } from 'react-virtuoso'

const frames = (n: number) => new Promise<void>(ok => (function next(k: number) { if (k === 0) ok(); else requestAnimationFrame(() => next(k - 1)) })(n))
const numbers = (from: number, n: number) => Array.from({ length: n }, (_, k) => from + k)
/** A row's height in the prepend scenario: varied, none the default. */
const tall = (n: number) => 30 + (n % 5) * 13

function mount(style: CSSProperties = {}) {
  const el = document.createElement('div')
  Object.assign(el.style, style)
  document.body.append(el)
  const root = createRoot(el)
  const ref = createRef<VirtuosoHandle>()
  const draw = (p: Partial<VirtuosoProps<number, unknown>>) =>
    flushSync(() => root.render(<Virtuoso<number> ref={ref} style={{ height: 200 }} itemContent={(_, n) => <div style={{ height: p.fixedItemHeight ?? tall(n) }}>{n}</div>} {...p} />))
  const seen = async () => {
    const state = await new Promise<StateSnapshot>(ok => ref.current!.getState(ok))
    return { drawn: el.querySelectorAll('[data-index]').length, ranges: state.ranges }
  }
  const end = () => {
    root.unmount()
    el.remove()
  }
  return { el, draw, seen, end }
}

const scenarios = {
  /** First mount with a fixed item height and height estimates: the library's precedence. */
  async firstMount() {
    const l = mount()
    l.draw({ data: numbers(0, 10), fixedItemHeight: 50, heightEstimates: [10, 20, 30] })
    await frames(3)
    const r = await l.seen()
    l.end()
    return r
  },
  /** A hidden list whose first index goes down before anything is measured, then shown. */
  async hiddenDecrease() {
    const l = mount({ display: 'none' })
    l.draw({ data: numbers(1000, 10), firstItemIndex: 1000, fixedItemHeight: undefined, itemContent: (_, n) => <div style={{ height: 50 }}>{n}</div> })
    l.draw({ data: numbers(997, 13), firstItemIndex: 997, itemContent: (_, n) => <div style={{ height: 50 }}>{n}</div> })
    await frames(2)
    l.el.style.display = ''
    await frames(5)
    const r = await l.seen()
    l.end()
    return r
  },
  /**
   * Rows put above at the heights given (given first, then a lower first index) while the
   * reader is near the top and goes on up into them: how far, at most, a row in the view moves
   * in a frame by anything but the reader.
   */
  async prepend() {
    const l = mount()
    const scroller = () => l.el.querySelector<HTMLElement>('[data-virtuoso-scroller]')!
    // The row at the top of the view, and where it is.
    const top = () => {
      const edge = scroller().getBoundingClientRect().top
      const row = [...l.el.querySelectorAll<HTMLElement>('[data-item-index]')].find(r => r.getBoundingClientRect().bottom > edge + 1)!
      return { n: row.dataset.itemIndex!, y: row.getBoundingClientRect().top }
    }
    const where = (n: string) => l.el.querySelector<HTMLElement>(`[data-item-index="${n}"]`)?.getBoundingClientRect().top ?? NaN
    l.draw({ data: numbers(1000, 30), firstItemIndex: 1000 })
    await frames(5)
    // The reader went down and came back near the top: every row passed is drawn and measured.
    for (const y of [100, 200, 300, 400, 300, 200, 100, 40]) {
      scroller().scrollTop = y
      await frames(3)
    }
    const heights = numbers(990, 10).map(tall)
    l.draw({ data: numbers(1000, 30), firstItemIndex: 1000, heightEstimates: heights })
    l.draw({ data: numbers(990, 40), firstItemIndex: 990, heightEstimates: heights })
    let moved = 0
    for (let k = 0; k < 20; k++) {
      const kept = top()
      await frames(1)
      moved = Math.max(moved, Math.abs(where(kept.n) - kept.y))
      if (k >= 3) scroller().scrollTop -= 24
    }
    l.end()
    return { moved }
  },
}

;(window as unknown as { scenarios: typeof scenarios }).scenarios = scenarios
