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

// A row's own frame, read when asked: each row's its own.
vi.mock('../../api/calls', () => ({
  outputRow: async (_agent: string, seq: number) => ({ seq, generation: 1, turn: 2, kind: 'tool', at: 'x', body: {}, raw: `frame of ${seq}` }),
}))

let n = 0
/** A row of generation 1 and turn `turn`, as the file holds it. */
const at = (turn: number | null, kind: OutputKind, body: Record<string, unknown>): OutputItem => ({ seq: ++n, generation: 1, turn, kind, at: '2026-12-10T00:00:00Z', body })
const row = (kind: OutputKind, body: Record<string, unknown>) => at(2, kind, body)

// Rows shaped exactly as the Codex adapter writes them (crates/workriver-sidecar: its items.rs,
// and its tests t9_*): a delta names the kind of its item (`of`); a command's input is its
// command line; a file change's diff is one unified text; an MCP call's input and output, and a
// dynamic tool's output, are what Codex gave, not text.
const codex = {
  msgDelta: (item: string, text: string) => ({ item, of: 'message', text }),
  message: (item: string, text: string) => ({ item, text, phase: 'final_answer' }),
  thinkDelta: (item: string, text: string) => ({ item, of: 'reasoning', text }),
  reasoning: (item: string, text: string) => ({ item, text }),
  outDelta: (item: string, text: string) => ({ item, of: 'tool', text }),
  command: (item: string, phase: 'started' | 'completed', more: Record<string, unknown> = {}) => ({ item, tool: 'command', phase, title: 'echo hi', input: 'echo hi', ...more }),
}

describe('blocks (5.3: one block per item of a turn)', () => {
  it("joins a message's deltas into one growing block, its whole message is its text, and draws no frame", () => {
    n = 0
    const b = blocks([row('delta', codex.msgDelta('msg_1', 'Hel')), row('frame', {}), row('delta', codex.msgDelta('msg_1', 'lo')), row('turn', { phase: 'started' })])
    expect(b.map(x => x.kind)).toEqual(['text', 'row'])
    expect(b[0]).toMatchObject({ text: 'Hello', raw: null, from: 1 })
    const whole = blocks([row('delta', codex.msgDelta('msg_2', 'x')), row('message', codex.message('msg_2', 'xy'))])
    expect(whole).toHaveLength(1)
    expect(whole[0]).toMatchObject({ text: 'xy', raw: 6 })
  })

  it("joins a delta to its item's block by the kind it names: a reasoning's folded, a command's output in its tool's block", () => {
    n = 0
    const b = blocks([
      row('delta', codex.thinkDelta('rs_1', 'plan ')),
      row('delta', codex.thinkDelta('rs_1', 'it')),
      row('tool', codex.command('call_1', 'started')),
      row('delta', codex.outDelta('call_1', '# not-a-heading\n')),
      row('delta', codex.outDelta('call_1', '[x](https://evil.invalid)')),
      row('reasoning', codex.reasoning('rs_1', 'plan it')),
    ])
    expect(b.map(x => x.kind)).toEqual(['thinking', 'tool'])
    expect(b[0]).toMatchObject({ text: 'plan it', raw: 6 })
    expect(b[1]).toMatchObject({ streamed: '# not-a-heading\n[x](https://evil.invalid)', raw: 3 })
  })

  it('keys an item by its start and turn: the same item id in two turns is two blocks, each in its place', () => {
    n = 0
    const b = blocks([
      at(1, 'message', codex.message('o', 'first reply')),
      at(1, 'tool', codex.command('c', 'completed', { output: 'one', exit: 0 })),
      at(1, 'turn', { phase: 'ended', how: 'finished' }),
      at(2, 'message', codex.message('o', 'second reply')),
      at(2, 'tool', codex.command('c', 'completed', { output: 'two', exit: 0 })),
    ])
    expect(b.map(x => [x.kind, x.from])).toEqual([['text', 1], ['tool', 2], ['row', 3], ['text', 4], ['tool', 5]])
    expect([b[0], b[3]].map(x => x.kind === 'text' && x.text)).toEqual(['first reply', 'second reply'])
    const again = blocks([{ ...at(1, 'message', codex.message('o', 'before')), generation: 1 }, { ...at(1, 'message', codex.message('o', 'after a restart')), generation: 2 }])
    expect(again).toHaveLength(2)
  })

  it("makes a tool's started and completed one block, with the completed row's frame; one whose turn ended without its end is not running", () => {
    n = 0
    const b = blocks([row('tool', codex.command('t', 'started')), row('notice', { text: 'n', level: 'info' }), row('tool', codex.command('t', 'completed', { exit: 0 }))])
    expect(b.map(x => x.kind)).toEqual(['tool', 'row'])
    expect(b[0]).toMatchObject({ from: 1, raw: 3, started: { seq: 1 }, last: { seq: 3 }, open: true })
    const left = blocks([row('tool', codex.command('t', 'started')), row('turn', { phase: 'ended', how: 'interrupted' })])
    expect(left[0]).toMatchObject({ open: false })
    expect(blocks([row('tool', codex.command('t', 'started'))])[0]).toMatchObject({ open: true })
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

  it("a command's output is plain text, folded to 12 lines with show all; its command line as Codex gives it", () => {
    const output = Array.from({ length: 20 }, (_, k) => `<i>line ${k}</i>`).join('\n')
    draw([row('tool', codex.command('call_1', 'completed', { title: 'cat x', input: 'cat x', output, exit: 1 }))])
    const pre = [...host.querySelectorAll('[data-plain]')]
    expect(pre[0]!.textContent).toBe('cat x')
    expect(pre[1]!.textContent!.split('\n')).toHaveLength(12)
    expect(host.querySelector('i')).toBeNull()
    expect(host.textContent).toContain('exit 1')
    act(() => host.querySelector<HTMLButtonElement>('[data-tool] button')!.click())
    expect(host.querySelectorAll('[data-plain]')[1]!.textContent!.split('\n')).toHaveLength(20)
  })

  it("a running command's streamed output is plain text in its block, once, never Markdown", () => {
    draw([row('tool', codex.command('call_1', 'started')), row('delta', codex.outDelta('call_1', '# not-a-heading\n')), row('delta', codex.outDelta('call_1', '[x](https://evil.invalid)'))])
    expect(host.querySelectorAll('[data-block]')).toHaveLength(1)
    expect(host.querySelector('h1, a, [data-prose]')).toBeNull()
    expect(host.querySelector('[data-tool]')!.textContent).toContain('# not-a-heading\n[x](https://evil.invalid)')
  })

  it("a reasoning's deltas are folded as thinking, never drawn open", () => {
    draw([row('delta', codex.thinkDelta('rs_1', 'secret ')), row('delta', codex.thinkDelta('rs_1', 'thoughts'))])
    expect(host.querySelector('[data-prose]')).toBeNull()
    expect(host.textContent).toContain('thinking')
    expect(host.textContent).not.toContain('secret')
  })

  it("an MCP call's input and output, and a dynamic tool's output, are drawn as JSON text", () => {
    draw([
      row('tool', { item: 'mcp_1', tool: 'mcp', phase: 'completed', title: 's/t', input: { q: '<b>x</b>' }, output: { message: 'tool unavailable' } }),
      row('tool', { item: 'dyn_1', tool: 'other', phase: 'completed', title: 'lookup', input: { id: 3 }, output: [{ type: 'inputText', text: 'found' }] }),
    ])
    const [mcp, dyn] = [...host.querySelectorAll('[data-tool]')]
    expect([...mcp!.querySelectorAll('[data-plain]')].map(p => JSON.parse(p.textContent!))).toEqual([{ q: '<b>x</b>' }, { message: 'tool unavailable' }])
    expect(mcp!.querySelector('b')).toBeNull()
    expect([...dyn!.querySelectorAll('[data-plain]')].map(p => JSON.parse(p.textContent!))).toEqual([{ id: 3 }, [{ type: 'inputText', text: 'found' }]])
  })

  it('a tool whose turn ended without its end is not running', () => {
    draw([row('tool', codex.command('call_1', 'started')), row('turn', { phase: 'ended', how: 'interrupted' })])
    expect(host.textContent).not.toContain('running')
    expect(host.textContent).toContain('its end was not reported')
  })

  it("a frame shown is its row's: a tool completed meanwhile offers its own", async () => {
    n = 0
    const started = row('tool', codex.command('call_1', 'started'))
    draw([started])
    await act(async () => host.querySelector<HTMLButtonElement>('[data-raw-ask]')!.click())
    expect(host.querySelector('[data-raw]')!.textContent).toBe('frame of 1')
    draw([started, row('tool', codex.command('call_1', 'completed', { exit: 0 }))])
    expect(host.querySelector('[data-raw]')).toBeNull()
    await act(async () => host.querySelector<HTMLButtonElement>('[data-raw-ask]')!.click())
    expect(host.querySelector('[data-raw]')!.textContent).toBe('frame of 2')
  })

  it('draws the quiet kinds in their words, a turn as a divider, and a reasoning folded', () => {
    draw([
      row('turn', { phase: 'ended', how: 'interrupted' }),
      row('turn', { phase: 'ended', how: 'finished', why: 'failed' }),
      row('unusable', { reason: 'quota' }),
      row('settled', { request: 3, how: 'withdrawn' }),
      row('reasoning', codex.reasoning('r', 'secret thoughts')),
    ])
    expect(host.textContent).toContain('turn 2 ended: interrupted')
    expect(host.textContent).toContain('turn 2 ended: failed')
    expect(host.textContent).toContain('quota used up')
    expect(host.textContent).toContain('request withdrawn')
    expect(host.textContent).toContain('thinking')
    expect(host.textContent).not.toContain('secret thoughts')
  })
})
