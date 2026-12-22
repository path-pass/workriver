import { act } from 'react'
import i18n from 'i18next'
import { createRoot } from 'react-dom/client'
import { VirtuosoMockContext } from 'react-virtuoso'
import { expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { Live } from '../../api/live'
import { LiveContext } from '../../api/useLive'
import type { Agent, OutputPage } from '../../api/wire'
import { Output } from './Output'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const agent: Agent = {
  id: 'a', machine: 'm', project: 'p', intent: 'i', role: 'worker', name: 'worker', harness: 'codex', model: null, generation: 1, turn: 1,
  state: 'idle', state_since_ms: 1000, unusable_reason: null, unusable_since_ms: null, started_by: { kind: 'user' }, start_error: null,
  runs_model: null, runs_version: null, closed_generation: null, blind: null, situation: { row: 'idle' },
}
const row = (seq: number, kind: string, body: unknown) => ({ seq, generation: 1, turn: 1, kind, at: '2026-12-10T00:00:00Z', body })
const pages: (OutputPage | Promise<OutputPage>)[] = []
vi.mock('../../api/calls', () => ({
  agentProcesses: async () => ({ items: [], complete: true }),
  output: async () => pages.shift()!,
}))

async function withOutput(check: (view: { host: HTMLElement; live: Live; drain: () => void; scroll: (top: number) => void }) => Promise<void>) {
  const live = new Live({ hidden: () => false }, () => 0)
  const host = document.createElement('div')
  document.body.append(host)
  const root = createRoot(host)
  vi.useFakeTimers()
  try {
    await act(async () => root.render(
      <LiveContext.Provider value={live}>
        <VirtuosoMockContext.Provider value={{ viewportHeight: 200, itemHeight: 40 }}>
          <Output agent={agent} tasks={[]} intentNo={1} nameOf={id => id} waiting={false} onWaiting={() => {}} onMessage={() => {}} />
        </VirtuosoMockContext.Provider>
      </LiveContext.Provider>,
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
    pages.push({ items, upto: 'replaced', file_changed: true })
    drain()
    await act(async () => live.notice({ kinds: ['output'] }))
    drain()
    scroll(0)
    expect(showAll()).not.toBeNull()
    expect(host.textContent).not.toContain('last line')
  })
})
