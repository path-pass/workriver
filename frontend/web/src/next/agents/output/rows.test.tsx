// An output's rows as page.md 5.3 draws them, and the harness's text drawn as text only (the
// task: "rendered as text only, never as markup"): HTML stays its text, a terminal's escape is
// drawn as its symbol, a Markdown image fetches nothing.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import type { OutputItem, OutputKind } from '../../api/types'
import { blocks, promptMessage } from './blocks'
import { BlockRow } from './Rows'
import { visible } from './text'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

let n = 0
const row = (kind: OutputKind, body: Record<string, unknown>): OutputItem => ({ seq: ++n, generation: 1, turn: 2, kind, at: '2026-12-10T00:00:00Z', body })

describe('blocks (5.3: one block per item)', () => {
  it("joins a message's deltas into one growing block, its whole message is its text, and draws no frame", () => {
    n = 0
    const b = blocks([row('delta', { item: 'a', text: 'Hel' }), row('frame', {}), row('delta', { item: 'a', text: 'lo' }), row('turn', { phase: 'started' })])
    expect(b.map(x => x.kind)).toEqual(['text', 'row'])
    expect(b[0]).toMatchObject({ text: 'Hello', raw: null, from: 1 })
    const whole = blocks([row('delta', { item: 'b', text: 'x' }), row('message', { item: 'b', text: 'xy' })])
    expect(whole).toHaveLength(1)
    expect(whole[0]).toMatchObject({ text: 'xy', raw: 6 })
  })

  it("makes a tool's started and completed one block, with the completed row's frame", () => {
    n = 0
    const b = blocks([row('tool', { item: 't', tool: 'command', phase: 'started', title: 'ls' }), row('notice', { text: 'n', level: 'info' }), row('tool', { item: 't', tool: 'command', phase: 'completed', title: 'ls', exit: 0 })])
    expect(b.map(x => x.kind)).toEqual(['tool', 'row'])
    expect(b[0]).toMatchObject({ from: 1, raw: 3, started: { seq: 1 }, last: { seq: 3 } })
  })

  it('keeps a row too large and one that cannot be read as blocks of their own', () => {
    const b = blocks([{ seq: 1, unreadable: true }, { seq: 2, generation: 1, turn: null, kind: 'tool', at: 'x', large: { body: 5_000_000, raw: 6_000_000 } }])
    expect(b.map(x => x.kind)).toEqual(['unreadable', 'large'])
  })

  it('names the message a prompt came from by its delivery', () => {
    expect(promptMessage('prompt:m42/agent:a1')).toBe('m42')
    expect(promptMessage('settle:3')).toBeNull()
  })
})

describe('the harness text drawn as text', () => {
  let root: Root, host: HTMLDivElement
  beforeEach(() => {
    host = document.createElement('div')
    document.body.append(host)
    root = createRoot(host)
  })
  afterEach(() => {
    act(() => root.unmount())
    host.remove()
    vi.unstubAllGlobals()
  })
  const draw = (items: OutputItem[]) => act(() => root.render(<>{blocks(items).map(b => <BlockRow key={b.from} b={b} agent="a1" onMessage={() => {}} />)}</>))

  it('shows each control character but tab and newline as its symbol', () => {
    expect(visible('a\u001b[31mred\u0007\tb\nc\u007f')).toBe('a␛[31mred␇\tb\nc␡')
  })

  it("an agent's Markdown: HTML stays text, a script runs nothing, an image fetches nothing, a link opens apart", () => {
    const fetched = vi.fn()
    vi.stubGlobal('fetch', fetched)
    draw([row('message', { item: 'm', text: '**bold** <b>raw</b> <script>window.ran=1</script>\n\n![cat](http://example.invalid/cat.png)\n\n[site](http://example.invalid/) \u001b[0m' })])
    const md = host.querySelector('[data-prose]')!
    expect(md.querySelector('strong')?.textContent).toBe('bold')
    expect(md.querySelector('b, script, img')).toBeNull()
    expect(md.textContent).toContain('<b>raw</b>')
    expect(md.textContent).toContain('<script>window.ran=1</script>')
    expect(md.querySelector('[data-image]')?.textContent).toBe('![cat](http://example.invalid/cat.png)')
    expect(md.querySelector('a')?.getAttribute('rel')).toBe('noopener noreferrer')
    expect(md.textContent).toContain('␛[0m')
    expect((window as { ran?: number }).ran).toBeUndefined()
    expect(fetched).not.toHaveBeenCalled()
  })

  it("a tool's output is plain text, folded to 12 lines with show all", () => {
    const output = Array.from({ length: 20 }, (_, k) => `<i>line ${k}</i>`).join('\n')
    draw([row('tool', { item: 't', tool: 'command', phase: 'completed', title: 'cat', input: { command: ['cat', 'x'], cwd: '/w' }, output, exit: 1 })])
    const pre = [...host.querySelectorAll('[data-plain]')]
    expect(pre[0]!.textContent).toBe('/w $ cat x')
    expect(pre[1]!.textContent!.split('\n')).toHaveLength(12)
    expect(host.querySelector('i')).toBeNull()
    expect(host.textContent).toContain('exit 1')
    act(() => host.querySelector<HTMLButtonElement>('[data-tool] button')!.click())
    expect(host.querySelectorAll('[data-plain]')[1]!.textContent!.split('\n')).toHaveLength(20)
  })

  it('draws the quiet kinds in their words, a turn as a divider, and a reasoning folded', () => {
    draw([
      row('turn', { phase: 'ended', how: 'interrupted' }),
      row('turn', { phase: 'ended', how: 'finished', why: 'failed' }),
      row('unusable', { reason: 'quota' }),
      row('settled', { request: 3, how: 'withdrawn' }),
      row('reasoning', { item: 'r', text: 'secret thoughts' }),
    ])
    expect(host.textContent).toContain('turn 2 ended: interrupted')
    expect(host.textContent).toContain('turn 2 ended: failed')
    expect(host.textContent).toContain('quota used up')
    expect(host.textContent).toContain('request withdrawn')
    expect(host.textContent).toContain('thinking')
    expect(host.textContent).not.toContain('secret thoughts')
  })
})
