import { act } from 'react'
import i18n from 'i18next'
import { createRoot } from 'react-dom/client'
import { VirtuosoMockContext, type VirtuosoProps } from 'react-virtuoso'
import { expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Live } from '../../api/live'
import { LiveContext } from '../../api/useLive'
import type { Agent, OutputPage } from '../../api/wire'
import { Acted } from '../acted'
import { Output } from './Output'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const agent: Agent = {
  id: 'a', machine: 'm', project: 'p', intent: 'i', role: 'worker', name: 'worker', harness: 'codex', model: null, generation: 1, turn: 1,
  state: 'idle', state_since_ms: 1000, unusable_reason: null, unusable_since_ms: null, started_by: { kind: 'user' }, start_error: null,
  runs_model: null, runs_version: null, closed_generation: null, blind: null, start_again: false, situation: { row: 'idle' },
}
const row = (seq: number, kind: string, body: unknown) => ({ file: 'a', seq, generation: 1, turn: 1, kind, at: '2026-12-10T00:00:00Z', body })
const pages: (OutputPage | Promise<OutputPage>)[] = []
vi.mock('../../api/calls', () => ({
  agentProcesses: async () => ({ items: [], complete: true }),
  output: async () => pages.shift()!,
}))

// Keep Virtuoso's real prepend, but replay the measured heights instead of the mock's fixed row sizes.
let replay: { measured?: (height: number) => void; rowsResized?: () => void } | undefined
vi.mock('react-virtuoso', async importOriginal => {
  const real = await importOriginal<typeof import('react-virtuoso')>()
  return {
    ...real,
    Virtuoso: (props: VirtuosoProps<unknown, unknown>) => {
      if (!replay) return <real.Virtuoso {...props} />
      replay.measured = props.totalListHeightChanged
      return <real.Virtuoso {...props} totalListHeightChanged={undefined} />
    },
  }
})

async function withOutput(check: (view: { host: HTMLElement; live: Live; drain: () => void; scroll: (top: number) => void }) => Promise<void>) {
  const live = new Live({ hidden: () => false }, () => 0)
  const host = document.createElement('div')
  document.body.append(host)
  const root = createRoot(host)
  vi.useFakeTimers()
  try {
    await act(async () => root.render(
      <TooltipProvider><LiveContext.Provider value={live}>
        <VirtuosoMockContext.Provider value={{ viewportHeight: 200, itemHeight: 40 }}>
          <Output acted={new Acted(() => {})} agent={agent} tasks={[]} intentNo={1} nameOf={id => id} waiting={false} onWaiting={() => {}} onMessage={async () => {}} />
        </VirtuosoMockContext.Provider>
      </LiveContext.Provider></TooltipProvider>,
    ))
    // Drain Virtuoso's initial positioning and the live reader's clock without waiting.
    const drain = () => act(() => { vi.runAllTimers() })
    const scroll = (top: number) => act(() => {
      const list = host.querySelector<HTMLElement>('[data-virtuoso-scroller]')!
      list.scrollTop = top
      list.dispatchEvent(new Event('scroll'))
    })
    drain()
    if (host.querySelector('[data-virtuoso-scroller]')) scroll(0)
    await check({ host, live, drain, scroll })
  } finally {
    act(() => root.unmount())
    host.remove()
    pages.length = 0
    vi.useRealTimers()
  }
}

it('shows a single quiet reason even before the first row, in the language of the output', async () => {
  pages.push({ items: [], upto: 'empty', stopped: 'source' })
  await withOutput(async ({ host, live, drain, scroll }) => {
    const list = () => host.querySelector('[data-output-list]')!
    expect(list().textContent).toBe('Further output was not sent: the output file could not be read')
    try {
      await act(async () => void (await i18n.changeLanguage('zh-CN')))
      expect(list().textContent).toBe('之后的输出没有送到：读不出输出文件')
      await act(async () => void (await i18n.changeLanguage('ja')))
      expect(list().textContent).toBe('これ以降の出力は届いていません：出力ファイルを読み取れません')
    } finally {
      await act(async () => void (await i18n.changeLanguage('en')))
    }
    pages.push({ items: [row(1, 'notice', { text: 'here', level: 'info' })], upto: 'next' })
    await act(async () => live.notice({ kinds: ['output'] }))
    drain()
    scroll(0)
    expect(list().textContent).toContain('here')
    expect(list().textContent).not.toContain('Further output')
  })
})

it('on a notice, adds the refusal as text after the last block and clears it when sending resumes', async () => {
  pages.push({ items: [row(1, 'notice', { text: 'last', level: 'info' })], upto: 'one' })
  await withOutput(async ({ host, live, drain }) => {
    const list = host.querySelector('[data-output-list]')!
    const why = () => list.querySelectorAll('[data-output-stopped]')
    expect(why()).toHaveLength(0)
    pages.push({ items: [], upto: 'one', stopped: 'bad <b>page</b>\u202e' })
    await act(async () => live.notice({ kinds: ['output'] }))
    expect(why()).toHaveLength(1)
    expect(why()[0]!.textContent).toBe('Further output was not sent: bad <b>page</b>⟨U+202E⟩')
    expect(why()[0]!.childElementCount).toBe(0)
    expect(list.textContent).toMatch(/last.*Further output/s)
    drain()
    pages.push({ items: [row(2, 'notice', { text: 'again', level: 'info' })], upto: 'two' })
    await act(async () => live.notice({ kinds: ['output'] }))
    expect(list.textContent).toContain('again')
    expect(why()).toHaveLength(0)
  })
})

// happy-dom has no layout or resize notifications. Replay the scroller dimensions and
// scroll limit from opening at the end, then measuring five blocks added above.
async function withPrepend(check: (list: HTMLElement, scroll: (top: number) => void, prepend: () => Promise<void>) => Promise<void>) {
  replay = {}
  vi.stubGlobal('ResizeObserver', class extends ResizeObserver {
    constructor(private notify: ResizeObserverCallback) { super(notify) }
    observe(_target: Element, options?: ResizeObserverOptions) {
      if (options?.box === 'border-box') replay!.rowsResized = () => this.notify([], this)
    }
  })
  const notes = (first: number, n: number) => Array.from({ length: n }, (_, i) => row(first + i, 'notice', { text: 'note' }))
  let giveOlder!: (page: OutputPage) => void
  pages.push({ items: notes(6, 19), upto: 'first', older: 'o1' }, new Promise<OutputPage>(resolve => { giveOlder = resolve }))
  await withOutput(async ({ host, drain, scroll }) => {
    const list = host.querySelector<HTMLElement>('[data-virtuoso-scroller]')!
    let height = 1572
    let top = 0
    Object.defineProperties(list, {
      clientHeight: { value: 637 },
      scrollHeight: { configurable: true, get: () => height },
      scrollTop: { get: () => top, set: (y: number) => { top = Math.min(y, list.scrollHeight - list.clientHeight) } },
    })
    replay!.measured?.(height)
    scroll(935)
    await check(list, scroll, async () => {
      height = 2121
      await act(async () => giveOlder({ items: notes(1, 5), upto: 'older' }))
      drain()
      expect(host.querySelector('[data-output-list]')!.getAttribute('data-count')).toBe('24')
      replay!.measured?.(height)
      replay!.rowsResized?.()
      height = 2110
      list.scrollTop = top // The browser clamps the old position to the shorter list.
      replay!.measured?.(height)
      replay!.rowsResized?.()
    })
  }).finally(() => {
    replay = undefined
    vi.unstubAllGlobals()
  })
}

it('moves with rows that come as its view gets shorter, and React has nothing to warn of', async () => {
  const notes = (first: number, n: number) => Array.from({ length: n }, (_, i) => row(first + i, 'notice', { text: 'note' }))
  pages.push({ items: notes(1, 10), upto: 'first' })
  await withOutput(async ({ host, live, drain, scroll }) => {
    const list = host.querySelector<HTMLElement>('[data-virtuoso-scroller]')!
    let [view, whole, top] = [200, 400, 0]
    Object.defineProperties(list, {
      clientHeight: { get: () => view },
      offsetHeight: { get: () => view },
      scrollHeight: { get: () => whole },
      scrollTop: { get: () => top, set: (y: number) => { top = Math.max(0, Math.min(y, whole - view)) } },
    })
    scroll(200)
    const warned = vi.spyOn(console, 'error').mockImplementation(() => {})
    const told: number[] = []
    list.addEventListener('scroll', () => told.push(top))
    // In one commit: five rows more, whose height the list reports in its layout effect, before
    // the room for them is there, and a head above that takes 40 px of the view.
    view = 160
    pages.push({ items: notes(11, 5), upto: 'second' })
    await act(async () => live.notice({ kinds: ['output'] }))
    // Moved as far as there is room, and told of it.
    expect(told).toEqual([240])
    whole = 600
    drain()
    expect(warned.mock.calls).toEqual([])
    warned.mockRestore()
  })
})

it('follows equal rows when Virtuoso announces their height before the DOM grows', async () => {
  await withPrepend(async (list, _, prepend) => {
    await prepend()
    replay!.measured?.(2220)
    Object.defineProperty(list, 'scrollHeight', { value: 2220 })
    replay!.rowsResized?.()
    expect(list.scrollTop).toBe(1583)
  })
})

it('leaves a taller row in view to be measured before following its new height', async () => {
  await withPrepend(async (list, scroll, prepend) => {
    await prepend()
    // A row estimated at 51 px is 233 px tall. Scrolling past the estimate drops it from the window.
    Object.defineProperty(list, 'scrollHeight', { value: 2292 })
    replay!.rowsResized?.()
    expect(list.scrollTop).toBe(1473)
    scroll(1473)
    expect(list.scrollTop).toBe(1473)
    replay!.measured?.(2292)
    expect(list.scrollTop).toBe(1655)
  })
})

it('holds the bottom when a prepend moves the view after the last resize', async () => {
  await withPrepend(async (list, scroll, prepend) => {
    await prepend()
    expect(list.scrollTop).toBe(1473)
    scroll(1435)
    scroll(1424)
    expect(list.scrollTop).toBe(1473)
  })
})

it('keeps following after a wheel turn that did not move the view', async () => {
  await withPrepend(async (list, _, prepend) => {
    list.dispatchEvent(new WheelEvent('wheel', { deltaY: 1 }))
    await prepend()
    expect(list.scrollTop).toBe(1473)
  })
})

it('keeps following after a touch that did not scroll vertically', async () => {
  await withPrepend(async (list, _, prepend) => {
    await prepend()
    list.dispatchEvent(new Event('touchmove'))
    Object.defineProperty(list, 'scrollHeight', { value: 2220 })
    replay!.rowsResized?.()
    replay!.measured?.(2220)
    expect(list.scrollTop).toBe(1583)
  })
})

it('a wheel turn that moved nothing does not let go at a later growth', async () => {
  await withPrepend(async list => {
    expect(list.scrollTop).toBe(935)
    // A sideways trackpad swipe over a diff can include a small upward delta.
    list.dispatchEvent(new WheelEvent('wheel', { deltaY: -1, deltaX: 40 }))
    Object.defineProperty(list, 'scrollHeight', { value: 1700 })
    replay!.rowsResized?.()
    replay!.measured?.(1700)
    expect(list.scrollTop).toBe(1063)
  })
})

it('a key that moved nothing does not let go at a later growth', async () => {
  await withPrepend(async list => {
    list.dispatchEvent(new KeyboardEvent('keydown', { key: 'Home', bubbles: true }))
    Object.defineProperty(list, 'scrollHeight', { value: 1700 })
    replay!.measured?.(1700)
    replay!.rowsResized?.()
    expect(list.scrollTop).toBe(1063)
  })
})

it('keeps following when Ctrl+wheel zooms without scrolling the list', async () => {
  await withPrepend(async list => {
    list.dispatchEvent(new WheelEvent('wheel', { deltaY: -100, ctrlKey: true }))
    Object.defineProperty(list, 'scrollHeight', { value: 1800 })
    replay!.measured?.(1800)
    replay!.rowsResized?.()
    expect(list.scrollTop).toBe(1163)
  })
})

it('recognises its own scroll even when the list grows again before the event', async () => {
  await withPrepend(async (list, scroll) => {
    list.dispatchEvent(new KeyboardEvent('keydown', { key: 'Home', bubbles: true }))
    Object.defineProperty(list, 'scrollHeight', { configurable: true, value: 1700 })
    replay!.measured?.(1700)
    expect(list.scrollTop).toBe(1063)
    Object.defineProperty(list, 'scrollHeight', { value: 1800 })
    scroll(1063)
    replay!.measured?.(1800)
    expect(list.scrollTop).toBe(1163)
  })
})

it('a key pressed between our write and its scroll event is not swallowed', async () => {
  await withPrepend(async (list, scroll) => {
    // a reply grows: we follow to 1063
    Object.defineProperty(list, 'scrollHeight', { configurable: true, value: 1700 })
    replay!.measured?.(1700)
    expect(list.scrollTop).toBe(1063)
    // the reader presses PageUp before our scroll event arrives; its smooth scroll lands a frame later
    list.dispatchEvent(new KeyboardEvent('keydown', { key: 'PageUp', bubbles: true }))
    scroll(1063) // our echo
    scroll(1000) // the key's scroll lands
    expect(list.scrollTop).toBe(1000)
    Object.defineProperty(list, 'scrollHeight', { configurable: true, value: 1800 })
    replay!.measured?.(1800)
    expect(list.scrollTop).toBe(1000)
  })
})

it.each(['pointerdown', 'touchstart'])('keeps a drag begun with %s between our write and its scroll event', async start => {
  await withPrepend(async (list, scroll) => {
    Object.defineProperty(list, 'scrollHeight', { configurable: true, value: 1700 })
    replay!.measured?.(1700)
    expect(list.scrollTop).toBe(1063)
    list.dispatchEvent(start === 'pointerdown' ? new PointerEvent(start) : new Event(start))
    scroll(1063)
    if (start === 'touchstart') list.dispatchEvent(new Event('touchmove'))
    scroll(1000)
    if (start === 'pointerdown') window.dispatchEvent(new PointerEvent('pointerup'))
    expect(list.scrollTop).toBe(1000)
    Object.defineProperty(list, 'scrollHeight', { value: 1800 })
    replay!.measured?.(1800)
    expect(list.scrollTop).toBe(1000)
  })
})

it('lets go if the resize sees the reader move before the scroll event arrives', async () => {
  await withPrepend(async (list, scroll, prepend) => {
    list.dispatchEvent(new WheelEvent('wheel', { deltaY: -150 }))
    list.scrollTop = 785
    await prepend()
    expect(list.scrollTop).toBe(985)
    scroll(985)
    expect(list.scrollTop).toBe(985)
  })
})

it('loses only the move that a prepend cancels exactly before the scroll event', async () => {
  await withPrepend(async (list, scroll, prepend) => {
    // Known limit: the five rows offset the 200 px move exactly. The height report
    // comes before the scroll event and sees the old top, so this one move is lost.
    list.dispatchEvent(new WheelEvent('wheel', { deltaY: -200 }))
    list.scrollTop = 735
    await prepend()
    expect(list.scrollTop).toBe(1473)
    scroll(1473)
    list.dispatchEvent(new WheelEvent('wheel', { deltaY: -200 }))
    scroll(1273)
    expect(list.scrollTop).toBe(1273)
  })
})

it('keeps a scrollbar drag that ends before the scroll event arrives', async () => {
  await withPrepend(async (list, scroll, prepend) => {
    list.dispatchEvent(new PointerEvent('pointerdown'))
    list.scrollTop = 835
    window.dispatchEvent(new PointerEvent('pointerup'))
    scroll(835)
    expect(list.scrollTop).toBe(835)
    await prepend()
    expect(list.scrollTop).toBe(1035)
  })
})

it.each([
  new WheelEvent('wheel', { deltaY: -1 }), new Event('touchmove'),
  new KeyboardEvent('keydown', { key: 'PageUp' }), new PointerEvent('pointerdown'),
])('lets the reader scroll away on $type and keeps the position the prepend gives them', async input => {
  await withPrepend(async (list, scroll, prepend) => {
    list.dispatchEvent(input)
    // The first pixel of a smooth scroll still counts as the bottom.
    scroll(934)
    scroll(835)
    expect(list.scrollTop).toBe(835)
    if (input.type === 'pointerdown') window.dispatchEvent(new PointerEvent('pointerup'))
    await prepend()
    // Virtuoso keeps the row in place by adding the five 40 px blocks above it.
    expect(list.scrollTop).toBe(1035)
    scroll(1035)
    expect(list.scrollTop).toBe(1035)
    list.dispatchEvent(new PointerEvent('pointerdown'))
    scroll(1473)
    window.dispatchEvent(new PointerEvent('pointerup'))
    scroll(1424)
    expect(list.scrollTop).toBe(1473)
  })
})

it('keeps the first index when a live block that began before a notice keeps growing after it', async () => {
  const delta = (seq: number) => row(seq, 'delta', { item: 'run', of: 'output', text: String(seq) })
  pages.push({ items: [delta(1), row(2, 'notice', { text: 'waiting', level: 'info' })], upto: '2' })
  await withOutput(async ({ host, live, drain, scroll }) => {
    const index = () => host.querySelector('[data-kind="notice"]')!.closest('[data-item-index]')!.getAttribute('data-item-index')
    const first = index()
    for (const seq of [3, 4, 5]) {
      pages.push({ items: [delta(seq)], upto: String(seq) })
      await act(async () => live.notice({ kinds: ['output'] }))
      drain()
      scroll(0)
      expect(host.querySelector('[data-tool] [data-output]')!.textContent).toContain(String(seq))
      expect(index()).toBe(first)
    }
  })
})

it('keeps a reasoning block open when an older page supplies its first row', async () => {
  const delta = (seq: number, text: string) => row(seq, 'delta', { item: 'r1', of: 'reasoning', text })
  const items = [
    delta(5, 'second half '), delta(6, 'more'),
    ...Array.from({ length: 60 }, (_, i) => row(i + 7, 'notice', { text: `note ${i}`, level: 'info' })),
  ]
  let giveOlder!: (page: OutputPage) => void
  pages.push({ items, upto: 'first', older: 'o1' }, new Promise<OutputPage>(resolve => { giveOlder = resolve }))
  await withOutput(async ({ host, drain, scroll }) => {
    const thinking = () => host.querySelector<HTMLElement>('[data-block="thinking"]')!
    const fold = () => thinking().querySelector<HTMLButtonElement>('button[aria-expanded]')!
    expect(thinking().dataset.seq).toBe('5')
    act(() => fold().click())
    expect(fold().getAttribute('aria-expanded')).toBe('true')

    await act(async () => giveOlder({ items: [delta(4, 'first half ')], upto: 'o0' }))
    drain()
    scroll(0)
    expect(thinking().dataset.seq).toBe('4')
    expect(fold().getAttribute('aria-expanded')).toBe('true')
    expect(thinking().textContent).toContain('first half second half more')
  })
})

it('keeps the opened parts of an output row when it scrolls out of the window and back', async () => {
  const output = 'line\n'.repeat(12) + 'last line'
  const input = 'x'.repeat(50_001) + 'input end'
  const items = [
    row(1, 'unknown', { detail: 'kept' }),
    row(2, 'tool', { item: 'run', tool: 'command', phase: 'completed', input, output, exit: 0 }),
    ...Array.from({ length: 60 }, (_, i) => row(i + 3, 'notice', { text: `note ${i}`, level: 'info' })),
  ]
  pages.push({ items, upto: 'first' })
  await withOutput(async ({ host, live, drain, scroll }) => {
    const fold = () => host.querySelector<HTMLButtonElement>('[data-seq="1"] button[aria-expanded]')!
    const showAll = () => host.querySelector<HTMLButtonElement>('[data-tool] [data-output] button')
    expect(fold().getAttribute('aria-expanded')).toBe('false')
    expect(host.textContent).not.toContain('last line')
    act(() => fold().click())
    act(() => showAll()!.click())
    expect(host.textContent).toContain('kept')
    expect(host.textContent).toContain('last line')

    scroll(1200)
    expect(host.querySelector('[data-seq="1"], [data-seq="2"]')).toBeNull()
    expect(host.textContent).toContain('note 30')
    pages.push({ items: [row(63, 'notice', { text: 'new', level: 'info' })], upto: 'next' })
    await act(async () => live.notice({ kinds: ['output'] }))
    expect(host.querySelector('[data-output-list]')!.getAttribute('data-count')).toBe('63')
    scroll(0)
    expect(fold().getAttribute('aria-expanded')).toBe('true')
    expect(host.textContent).toContain('kept')
    expect(host.textContent).toContain('last line')
    expect(host.textContent).not.toContain('input end')

    act(() => fold().click())
    scroll(1200)
    scroll(0)
    expect(fold().getAttribute('aria-expanded')).toBe('false')
    expect(host.textContent).toContain('last line')

    // A new file can reuse every sequence number.
    pages.push({ items: items.map(r => ({ ...r, file: 'b', generation: 2 })), upto: 'next' })
    drain()
    await act(async () => live.notice({ kinds: ['output'] }))
    drain()
    scroll(0)
    expect(host.textContent).toContain('last line')
    scroll(items.length * 40)
    expect(showAll()).not.toBeNull()
    expect(host.textContent).not.toContain('last line')
  })
})
