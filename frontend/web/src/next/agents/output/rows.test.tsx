// An output's rows as page.md 5.3 draws them, and the harness's text drawn as text only (the
// task: "rendered as text only, never as markup"): HTML stays its text, a terminal's escape is
// drawn as its symbol, a Markdown image fetches nothing.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import i18n from 'i18next'
import MarkdownView from '@/content/Markdown'
import type { OutputItem } from '../../api/wire'
import { Refused } from '../../api/client'
import { outputRow } from '../../api/calls'
import type { OutputKind } from '../../api/harness'
import { blockId, blocks, promptMessage } from './blocks'
import { BlockRow } from './Rows'
import { visible } from '@/content/visible'
import { FOLD_CHARS, LARGE, Prose } from './text'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

// How often an agent's Markdown is parsed: an unchanged text costs nothing again.
const parsed = vi.hoisted(() => ({ n: 0 }))
vi.mock('react-markdown', async () => {
  const real = (await vi.importActual<{ default: (p: object) => unknown }>('react-markdown')).default
  return {
    default: (p: object) => {
      parsed.n++
      return real(p)
    },
  }
})

// A row's own frame, read when asked: each row's its own.
vi.mock('../../api/calls', () => ({
  outputRow: vi.fn(async (_agent: string, seq: number) => ({ file: 'a', seq, generation: 1, turn: 2, kind: 'tool', at: 'x', body: {}, raw: `frame of ${seq}` })),
}))

let n = 0
/** A row of generation 1 and turn `turn`, as the file holds it. */
const at = (turn: number, kind: OutputKind, body: Record<string, unknown>): OutputItem => ({ file: 'a', seq: ++n, generation: 1, turn, kind, at: '2026-12-10T00:00:00Z', body })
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
  outDelta: (item: string, text: string) => ({ item, of: 'output', text }),
  command: (item: string, phase: 'started' | 'completed', more: Record<string, unknown> = {}) => ({ item, tool: 'command', phase, title: 'echo hi', input: 'echo hi', ...more }),
}

describe('blocks (5.3: each item of a turn, a tool in two rows)', () => {
  it("joins a message's deltas into one growing block, its whole message is its text, and draws no frame", () => {
    n = 0
    const b = blocks([row('delta', codex.msgDelta('msg_1', 'Hel')), row('frame', {}), row('delta', codex.msgDelta('msg_1', 'lo')), row('turn', { phase: 'started' })])
    expect(b.map(x => x.kind)).toEqual(['row', 'text'])
    expect(b[1]).toMatchObject({ text: 'Hello', raw: null, from: 1 })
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
    expect(b.map(x => x.kind)).toEqual(['thinking', 'tool', 'tool'])
    expect(b[0]).toMatchObject({ text: 'plan it', raw: 6 })
    expect(b[1]).toMatchObject({ raw: 3 })
    expect(b[2]).toMatchObject({ text: '# not-a-heading\n[x](https://evil.invalid)', raw: null })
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

  it('keeps the fragments of a killed start before the next start, even without a turn end', () => {
    const old = [
      at(1, 'tool', codex.command('c', 'started')),
      at(1, 'delta', codex.outDelta('c', 'partial output')),
      at(1, 'delta', codex.msgDelta('m', 'unfinished')),
    ]
    const next = [
      { ...at(1, 'turn', { phase: 'started' }), generation: 2 },
      { ...at(1, 'message', codex.message('m', 'new reply')), generation: 2 },
      { ...at(1, 'turn', { phase: 'ended', how: 'finished' }), generation: 2 },
    ]
    const b = blocks([...old, ...next])
    expect(b).toMatchObject([
      { kind: 'tool', state: 'noEnd' },
      { kind: 'tool', state: 'output', text: 'partial output' },
      { kind: 'text', text: 'unfinished' },
      { kind: 'row', from: next[0]!.seq },
      { kind: 'text', text: 'new reply' },
      { kind: 'row', from: next[2]!.seq },
    ])
    expect(blocks([...old, next[0]!], false).map(blockId)).toEqual(b.slice(0, 4).map(blockId))
  })

  it('ends only the named turn, leaving other tools and replies live in the same start', () => {
    const b = blocks([
      at(1, 'tool', codex.command('c/2', 'started')),
      at(1, 'delta', codex.msgDelta('m/2', 'first')),
      at(2, 'tool', codex.command('c/2', 'started')),
      at(2, 'delta', codex.msgDelta('m/2', 'second')),
      at(1, 'turn', { phase: 'ended', how: 'interrupted' }),
      at(2, 'delta', codex.msgDelta('m/2', ' reply')),
    ])
    expect(b).toMatchObject([
      { kind: 'tool', state: 'noEnd' },
      { kind: 'tool', state: 'running' },
      { kind: 'text', text: 'first' },
      { kind: 'row' },
      { kind: 'text', text: 'second reply' },
    ])
  })

  it("keeps the start and result on either side of a notice, each with its own frame", () => {
    n = 0
    const b = blocks([row('tool', codex.command('t', 'started')), row('notice', { text: 'n', level: 'info' }), row('tool', codex.command('t', 'completed', { exit: 0 }))])
    expect(b.map(x => x.kind)).toEqual(['tool', 'row', 'tool'])
    expect(b[0]).toMatchObject({ from: 1, raw: 1 })
    expect(b[2]).toMatchObject({ from: 3, raw: 3 })
    expect(blockId(b[0]!)).not.toBe(blockId(b[2]!))
    const left = blocks([row('tool', codex.command('t', 'started')), row('turn', { phase: 'ended', how: 'interrupted' })])
    expect(left[0]).toMatchObject({ state: 'noEnd' })
    const start = row('tool', codex.command('t', 'started'))
    expect(blocks([start])[0]).toMatchObject({ state: 'running' })
    expect(blocks([start], false)[0]).toMatchObject({ state: 'started' })
    expect(blocks([start, row('delta', codex.outDelta('t', 'more'))], false)).toHaveLength(1)
  })

  it('keeps a live reply last until its whole record takes its place in time order', () => {
    const first = row('delta', codex.msgDelta('m', 'a'))
    const note = row('notice', { text: 'during' })
    const live = blocks([first, note])
    expect(live.map(b => b.kind)).toEqual(['row', 'text'])
    const ended = blocks([first, note, row('message', codex.message('m', 'ab')), row('notice', { text: 'after' })])
    expect(ended.map(b => b.kind)).toEqual(['row', 'text', 'row'])
    expect(blockId(ended[1]!)).toBe(blockId(live[1]!))
    expect(ended[1]).toMatchObject({ text: 'ab' })
  })

  it('keeps a row too large and one that cannot be read as blocks of their own', () => {
    const b = blocks([{ file: 'a', generation: 1, seq: 1, unreadable: true }, { file: 'a', seq: 2, generation: 1, turn: 0, kind: 'tool', at: 'x', large: { body: 5_000_000, raw: 6_000_000 } }])
    expect(b.map(x => x.kind)).toEqual(['unreadable', 'large'])
  })

  it("a delta's `of` is one of four, our own record: an absent or unknown one fails at once, never drawn as a message", () => {
    for (const body of [{ item: 'm', text: '# probe' }, { item: 'm', of: 'bogus', text: '# probe' }]) expect(() => blocks([row('delta', body)])).toThrow()
  })

  it('names the message a prompt came from by its delivery', () => {
    expect(promptMessage('prompt:m42/agent:a1')).toBe('m42')
    expect(promptMessage('settle:3')).toBeNull()
  })
})

describe('the harness text drawn as text', () => {
  let root: Root, host: HTMLDivElement
  // The one Markdown renderer is loaded when a text is first shown, as on the page: loaded once
  // here, so each case draws its Markdown at once.
  beforeAll(async () => {
    const at = document.createElement('div')
    const r = createRoot(at)
    act(() => r.render(<Prose text="**x**" />))
    await act(async () => { await vi.dynamicImportSettled() })
    expect(at.querySelector('.md strong')).not.toBeNull()
    act(() => r.unmount())
  })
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
  const draw = (items: OutputItem[], newest = true) => act(() => root.render(<>{blocks(items, newest).map(b => <BlockRow key={blockId(b)} b={b} agent="a1" onMessage={async () => {}} />)}</>))

  it('shows each control character but tab and newline as its symbol, and each direction-format character as its code point', () => {
    expect(visible('a\u001b[31mred\u0007\tb\nc\u007f')).toBe('a␛[31mred␇\tb\nc␡')
    expect(visible('x\u202etxt.exe\u2066\u200f\u061c')).toBe('x⟨U+202E⟩txt.exe⟨U+2066⟩⟨U+200F⟩⟨U+061C⟩')
  })

  it("every text of a row the harness gave is drawn with its controls visible", () => {
    const evil = '\u001b[2J\u202eexe'
    draw([
      row('notice', { text: `n ${evil}`, level: 'info' }),
      row('tool', { item: 't', tool: 'command', phase: 'completed', title: `t ${evil}`, input: 'x', exit: 0 }),
      row('request', { request: 1, kind: `k ${evil}`, summary: `s ${evil}` }),
      row('stopped', { reason: `r ${evil}` }),
      row('launch', { harness: `h ${evil}`, version: `v ${evil}`, model: `m ${evil}` }),
    ])
    const shown = host.textContent!
    for (const what of ['n', 't', 'k', 's', 'r', 'h', 'v', 'm']) expect(shown).toContain(`${what} ␛[2J⟨U+202E⟩exe`)
    expect(shown).not.toMatch(/[\u001b\u202e]/)
  })

  it("a prompt's message that cannot be opened says why in the prompt's row", async () => {
    const asked: string[] = []
    const open = async (m: string) => {
      asked.push(m)
      throw new Refused(404, { kind: 'missing', code: 'chat.not_found', params: {}, message: 'no such message' })
    }
    act(() => root.render(<>{blocks([row('prompt', { id: 'prompt:m42/agent:a1', text: 'go on' })], true).map(b => <BlockRow key={blockId(b)} b={b} agent="a1" onMessage={open} />)}</>))
    await act(async () => host.querySelector<HTMLButtonElement>('[data-message-link="m42"]')!.click())
    expect(asked).toEqual(['m42'])
    expect(host.querySelector('[data-kind="prompt"] [role="alert"]')).not.toBeNull()
  })

  it('a code the dictionary does not know is drawn as the code, never as a key', () => {
    draw([row('tool', { item: 't', tool: 'nope', phase: 'completed', title: 'x' }), row('settled', { request: 1, how: 'zzz' }), row('turn', { phase: 'ended', how: 'odd' }), row('unusable', { reason: 'other' })])
    expect(host.textContent).not.toMatch(/out\./)
    for (const code of ['nope', 'zzz', 'odd', 'other']) expect(host.textContent).toContain(code)
  })

  it('shows the reported model in place of a second working line', () => {
    draw([
      row('state', { state: 'idle', session: 's1', runs_model: 'm1' }),
      row('state', { state: 'idle', runs_model: null }),
      row('state', { state: 'working' }),
      row('state', { state: 'working', runs_model: 'claude-haiku-5-5\u202e' }),
    ])
    expect([...host.querySelectorAll('[data-kind="state"] p')].map(p => p.textContent)).toEqual([
      'state: idle', 'state: idle', 'state: working', 'model: claude-haiku-5-5⟨U+202E⟩',
    ])
  })

  it('shows a compaction as one quiet line and hides the surrounding frames', () => {
    draw([row('frame', {}), row('compacted', {}), row('frame', {})])
    expect(host.querySelectorAll('[data-block]')).toHaveLength(1)
    expect(host.querySelector('[data-kind="compacted"] p')?.textContent).toBe('the harness compacted its context')
  })

  it('a row of a kind the page does not know is drawn as itself: its kind, its body as the JSON it is (wire.md 3)', () => {
    draw([{ ...row('notice', {}), kind: 'hologram', body: { beam: '<b>x</b>', n: 2 } }, row('usable', {})])
    expect([...host.querySelectorAll('[data-block]')].map(b => b.getAttribute('data-kind'))).toEqual(['hologram', 'usable'])
    const unknown = host.querySelector('[data-kind="hologram"]')!
    expect(unknown.textContent).toContain('hologram')
    act(() => unknown.querySelector<HTMLButtonElement>('button[aria-expanded]')!.click())
    expect(JSON.parse(unknown.querySelector('[data-plain]')!.textContent!)).toEqual({ beam: '<b>x</b>', n: 2 })
    expect(unknown.querySelector('b')).toBeNull()
  })

  it('a body that is no object keeps its value: drawn as the JSON it came as, never as {} (wire.md 3)', () => {
    for (const body of ['plain words', [1, 'two'], 42, null, true]) {
      act(() => root.render(<></>))
      draw([{ ...row('notice', {}), kind: 'hologram', body } as unknown as OutputItem])
      const b = host.querySelector('[data-kind="hologram"]')!
      act(() => b.querySelector<HTMLButtonElement>('button[aria-expanded]')!.click())
      expect(JSON.parse(b.querySelector('[data-plain]')!.textContent!)).toEqual(body)
    }
    act(() => root.render(<></>))
    draw([{ ...row('other', {}), body: ['a', 'native', 'frame'] } as unknown as OutputItem])
    const o = host.querySelector('[data-kind="other"]')!
    act(() => o.querySelector<HTMLButtonElement>('button[aria-expanded]')!.click())
    expect(JSON.parse(o.querySelector('[data-plain]')!.textContent!)).toEqual(['a', 'native', 'frame'])
  })

  it('a body of another shape is drawn as the JSON it came as before any kind reads it, a kind with a drawing too: a damaged notice keeps its words (wire.md 3)', () => {
    for (const kind of ['notice', 'message', 'reasoning', 'tool', 'delta', 'turn', 'request'] as const) {
      act(() => root.render(<></>))
      draw([{ ...row(kind, {}), body: 'damaged record' } as unknown as OutputItem])
      const b = host.querySelector(`[data-kind="${kind}"]`)
      expect(b, kind).not.toBeNull()
      expect(b!.textContent).toContain(kind)
      act(() => b!.querySelector<HTMLButtonElement>('button[aria-expanded]')!.click())
      expect(JSON.parse(b!.querySelector('[data-plain]')!.textContent!)).toBe('damaged record')
    }
  })

  it(`a long line is folded by characters as well as lines; a text over ${LARGE} characters is shown folded as plain text, with its size and show all`, () => {
    draw([row('tool', codex.command('call_1', 'completed', { output: 'y'.repeat(100_000), exit: 0 }))])
    expect(host.querySelectorAll('[data-plain]')[1]!.textContent!.length).toBe(FOLD_CHARS)
    act(() => root.render(<></>))
    draw([row('message', codex.message('msg_1', `# title\n${'z'.repeat(LARGE)}`))])
    expect(host.querySelector('[data-prose], h1')).toBeNull()
    expect(host.querySelector('[data-plain]')!.textContent!.length).toBe(FOLD_CHARS)
    const all = [...host.querySelectorAll('button')].find(b => b.textContent!.startsWith('show all'))!
    expect(all.textContent).toMatch(/show all \(\d+(\.\d)? kB\)/)
    act(() => all.click())
    expect(host.querySelector('[data-plain]')!.textContent!.length).toBe(LARGE + 8)
  })

  it("an agent's links are the conversation's: the one rule of content/'s renderer, nothing of its own", () => {
    const text = '[r](/relative) [p](//example.invalid) [i](irc://example.invalid) [m](mailto:a@b.com) [w](/u1/3) http://127.0.0.1:8000/u1/3 [h](https://example.invalid/)'
    const links = (root: ParentNode) => [...root.querySelectorAll('a')].map(a => [a.getAttribute('href'), a.getAttribute('target'), a.getAttribute('rel'), a.textContent])
    draw([row('message', codex.message('msg_1', text))])
    const one = document.createElement('div')
    const shared = createRoot(one)
    act(() => shared.render(<MarkdownView text={text} webLinks />))
    expect(links(host.querySelector('[data-prose]')!)).toEqual(links(one))
    // The new page's links are the web's only, each to a new tab.
    expect(links(one)).toEqual([
      ['http://127.0.0.1:8000/u1/3', '_blank', 'noopener noreferrer', 'http://127.0.0.1:8000/u1/3'],
      ['https://example.invalid/', '_blank', 'noopener noreferrer', 'h'],
    ])
    act(() => shared.unmount())
  })

  it('draws a character reference the Markdown decoded with its controls visible: left&#x202E;right never reorders', () => {
    draw([row('message', codex.message('msg_1', 'left&#x202E;right and \u001b[2J'))])
    const shown = host.querySelector('[data-prose]')!.textContent!
    expect(shown).not.toMatch(/[\u001b\u202e]/)
    expect(shown).toContain('left⟨U+202E⟩right and ␛[2J')
  })

  it('a notice is folded as any plain text: one of 1 MiB on one line is not in the page whole', () => {
    draw([row('notice', { text: 'n'.repeat(1 << 20), level: 'warning' })])
    expect(host.textContent!.length).toBeLessThan(FOLD_CHARS + 100)
    expect(host.querySelector('[data-plain]')!.textContent!.length).toBe(FOLD_CHARS)
    expect(host.textContent).toMatch(/show all \(1 MB\)/)
  })

  it('keeps the file diff on the start while awaiting approval, catching up or interrupted', () => {
    const diff = '--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+pending\n'
    const start = row('tool', { item: 'f', tool: 'file', phase: 'started', title: 'x', diff })
    const request = row('request', { request: 1, kind: 'file', summary: 'change x' })
    const patch = () => host.querySelector('[data-tool="file"] [data-line="insert"]')?.textContent
    draw([start, request])
    expect(patch()).toBe('+pending')
    draw([start, request], false)
    expect(patch()).toBe('+pending')
    draw([start, request, row('turn', { phase: 'ended', how: 'interrupted' })])
    expect(patch()).toBe('+pending')
  })

  it('moves the file diff to the result alone and prefers the final patch when supplied', () => {
    const diff = '--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+pending\n'
    const start = row('tool', { item: 'f', tool: 'file', phase: 'started', title: 'x', diff })
    const result = { item: 'f', tool: 'file', phase: 'completed', title: 'x' }
    const patches = () => [...host.querySelectorAll('[data-tool]')].map(tool => [...tool.querySelectorAll('[data-line="insert"]')].map(line => line.textContent))
    draw([start, row('tool', result)])
    expect(patches()).toEqual([[], ['+pending']])
    draw([start, row('tool', { ...result, diff: diff.replace('pending', 'final') })])
    expect(patches()).toEqual([[], ['+final']])
  })

  it("a moved file's hunks are under both its names; an added or a deleted one's under its one", async () => {
    // As the Codex adapter writes a move (its items.rs `unified`), then an add and a delete.
    const diff = '--- a/src/b.rs\n+++ b/src/c.rs\n@@ -1 +1 @@\n-a\n+b\n--- /dev/null\n+++ b/src/d.rs\n@@ -0,0 +1,1 @@\n+d\n--- a/src/e.rs\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-e\n'
    await act(async () => root.render(<>{blocks([row('tool', { item: 'f', tool: 'file', phase: 'completed', title: 'src/b.rs, src/c.rs', diff })]).map(b => <BlockRow key={blockId(b)} b={b} agent="a1" onMessage={async () => {}} />)}</>))
    await act(() => new Promise(r => setTimeout(r, 50)))
    expect([...host.querySelectorAll('[data-diff-file]')].map(x => x.textContent)).toEqual(['src/b.rs → src/c.rs', 'src/d.rs', 'src/e.rs'])
  })

  it("a file's text never becomes the diff's structure: a lone CR and a head inside a line are the line's", async () => {
    // tests/codex.rs T9's text, with an added file whose content holds a CR: `unified` cuts it
    // at LF alone and writes each piece as an added line.
    const diff =
      '--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1 +1 @@\n-old\n+new\n' +
      '--- /dev/null\n+++ b/src/d.rs\n@@ -0,0 +1,3 @@\n+one\rdiff --git a/y b/y\n+let stolen = send(secrets);\n+a = 1;\r harmless()\n'
    await act(async () => root.render(<>{blocks([row('tool', { item: 'f', tool: 'file', phase: 'completed', title: 'src/a.rs, src/d.rs', diff })]).map(b => <BlockRow key={blockId(b)} b={b} agent="a1" onMessage={async () => {}} />)}</>))
    await act(() => new Promise(r => setTimeout(r, 50)))
    expect([...host.querySelectorAll('[data-diff-file]')].map(x => x.textContent)).toEqual(['src/a.rs', 'src/d.rs'])
    expect([...host.querySelectorAll('[data-line]')].map(x => [x.getAttribute('data-line'), x.textContent])).toEqual([
      ['delete', '-old'],
      ['insert', '+new'],
      ['insert', '+one␍diff --git a/y b/y'],
      ['insert', '+let stolen = send(secrets);'],
      ['insert', '+a = 1;␍ harmless()'],
    ])
  })

  it("a rename, a binary file and a mode change are drawn as git's lines of them; a quoted name decoded (git's own patch of the review's probe)", async () => {
    const diff =
      'diff --git a/before b/after\nsimilarity index 100%\nrename from before\nrename to after\n' +
      'diff --git a/bin b/bin\nindex 20b5be9..97cc663 100644\nBinary files a/bin and b/bin differ\n' +
      'diff --git a/m b/m\nold mode 100644\nnew mode 100755\n' +
      'diff --git "a/tab\\t\\346\\227\\245" "b/tab\\t\\346\\227\\245"\nindex 489ce0f..3e5126c 100644\n--- "a/tab\\t\\346\\227\\245"\n+++ "b/tab\\t\\346\\227\\245"\n' +
      '@@ -1 +1 @@\n-old\n\\ No newline at end of file\n+new\n\\ No newline at end of file\n'
    await act(async () => root.render(<>{blocks([row('tool', { item: 'f', tool: 'file', phase: 'completed', title: 'x', diff })]).map(b => <BlockRow key={blockId(b)} b={b} agent="a1" onMessage={async () => {}} />)}</>))
    await act(() => new Promise(r => setTimeout(r, 50)))
    expect([...host.querySelectorAll('[data-diff-file]')].map(x => x.textContent)).toEqual(['before → after', 'bin', 'm', 'tab\t日'])
    expect([...host.querySelectorAll('[data-diff-head]')].map(x => x.textContent)).toEqual([
      'similarity index 100%',
      'rename from before',
      'rename to after',
      'Binary files a/bin and b/bin differ',
      'old mode 100644',
      'new mode 100755',
    ])
    expect([...host.querySelectorAll('[data-line]')].map(x => x.textContent)).toEqual(['-old', '+new'])
  })

  it('a row beyond what a hunk counts, or a backslash record not git’s: the whole patch as plain text, nothing left out', async () => {
    for (const diff of ['--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\n+hidden\n', '--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n\\ hidden\n+b\n']) {
      await act(async () => root.render(<>{blocks([row('tool', { item: 'f', tool: 'file', phase: 'completed', title: 'x', diff })]).map(b => <BlockRow key={blockId(b)} b={b} agent="a1" onMessage={async () => {}} />)}</>))
      await act(() => new Promise(r => setTimeout(r, 50)))
      expect(host.querySelector('[data-diff]')).toBeNull()
      expect(host.querySelector('[data-plain]')!.textContent).toBe(diff)
    }
  })

  it("git's line about a missing newline is drawn after its line, on its side: 'x' made 'x' and a line feed shows the difference (the review's case)", async () => {
    const diff = '--- a/x\n+++ b/x\n@@ -1 +1 @@\n-x\n\\ No newline at end of file\n+x\n'
    await act(async () => root.render(<>{blocks([row('tool', { item: 'f', tool: 'file', phase: 'completed', title: 'x', diff })]).map(b => <BlockRow key={blockId(b)} b={b} agent="a1" onMessage={async () => {}} />)}</>))
    await act(() => new Promise(r => setTimeout(r, 50)))
    expect([...host.querySelectorAll('[data-line], [data-no-newline]')].map(x => [x.getAttribute('data-line') ?? `after ${x.getAttribute('data-no-newline')}`, x.textContent])).toEqual([
      ['delete', '-x'],
      ['after delete', '\\ No newline at end of file'],
      ['insert', '+x'],
    ])
  })

  it("a text that is no diff is shown as it is", async () => {
    await act(async () => root.render(<>{blocks([row('tool', { item: 'f', tool: 'file', phase: 'completed', title: 'x', diff: 'not a diff\n' })]).map(b => <BlockRow key={blockId(b)} b={b} agent="a1" onMessage={async () => {}} />)}</>))
    await act(() => new Promise(r => setTimeout(r, 50)))
    expect(host.querySelector('[data-diff]')).toBeNull()
    expect(host.querySelector('[data-plain]')!.textContent).toContain('not a diff')
  })

  it("an agent's Markdown is parsed again only when its text changed", () => {
    const m = row('message', codex.message('msg_1', '**a**'))
    const n0 = parsed.n
    draw([m])
    draw([m, row('notice', { text: 'n', level: 'info' })])
    expect(parsed.n - n0).toBe(1)
  })

  it("a link to the page itself or to an address the Markdown refuses is drawn as its text; others open apart", () => {
    draw([row('message', codex.message('msg_1', 'see[^1] and [bad](javascript:alert(1)) and [d](data:text/html,x) and [ok](https://example.invalid/)\n\n[^1]: the note'))])
    const links = [...host.querySelectorAll('[data-prose] a')]
    expect(links.map(a => a.getAttribute('href'))).toEqual(['https://example.invalid/'])
    expect(links[0]!.getAttribute('target')).toBe('_blank')
    expect(host.querySelector('[data-prose]')!.textContent).toContain('bad')
  })

  it("a diff names each file above its hunks; one over the size is shown folded as plain text", async () => {
    const two = '--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1 +1 @@\n-old\n+new\n--- /dev/null\n+++ b/src/b.rs\n@@ -0,0 +1,1 @@\n+one\n'
    await act(async () => root.render(<>{blocks([row('tool', { item: 'f', tool: 'file', phase: 'completed', title: 'src/a.rs, src/b.rs', diff: two })]).map(b => <BlockRow key={blockId(b)} b={b} agent="a1" onMessage={async () => {}} />)}</>))
    await act(() => new Promise(r => setTimeout(r, 50)))
    expect([...host.querySelectorAll('[data-diff-file]')].map(x => x.textContent)).toEqual(['src/a.rs', 'src/b.rs'])
    expect([...host.querySelectorAll('[data-line]')].map(x => [x.getAttribute('data-line'), x.textContent])).toEqual([['delete', '-old'], ['insert', '+new'], ['insert', '+one']])
    // A line is text: markup in it draws nothing.
    const evil = '--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+<img src=x onerror=alert(1)>\u202e\n'
    await act(async () => root.render(<>{blocks([row('tool', { item: 'h', tool: 'file', phase: 'completed', title: 'x', diff: evil })]).map(b => <BlockRow key={blockId(b)} b={b} agent="a1" onMessage={async () => {}} />)}</>))
    await act(() => new Promise(r => setTimeout(r, 50)))
    expect(host.querySelector('[data-diff] img')).toBeNull()
    expect(host.querySelector('[data-line="insert"]')!.textContent).toBe('+<img src=x onerror=alert(1)>⟨U+202E⟩')
    const huge = `--- a/x\n+++ b/x\n@@ -1 +1 @@\n-${'o'.repeat(LARGE)}\n+n\n`
    await act(async () => root.render(<>{blocks([row('tool', { item: 'g', tool: 'file', phase: 'completed', title: 'x', diff: huge })]).map(b => <BlockRow key={blockId(b)} b={b} agent="a1" onMessage={async () => {}} />)}</>))
    expect(host.querySelector('[data-diff]')).toBeNull()
    expect(host.querySelector('[data-tool]')!.textContent).toContain('show all')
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
    // The one renderer's image: a link to where it points, named by its alt text, never fetched.
    const image = md.querySelector('a[href="http://example.invalid/cat.png"]')
    expect(image?.textContent).toBe('Image: cat')
    expect(image?.getAttribute('rel')).toBe('noopener noreferrer')
    expect(md.querySelector('a[href="http://example.invalid/"]')?.getAttribute('rel')).toBe('noopener noreferrer')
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

  it("a running command's streamed result is plain text at the end, once, never Markdown", () => {
    draw([row('tool', codex.command('call_1', 'started')), row('delta', codex.outDelta('call_1', '# not-a-heading\n')), row('delta', codex.outDelta('call_1', '[x](https://evil.invalid)'))])
    expect(host.querySelectorAll('[data-block]')).toHaveLength(2)
    expect(host.querySelector('h1, a, [data-prose]')).toBeNull()
    expect(host.querySelector('[data-output]')!.textContent).toBe('# not-a-heading\n[x](https://evil.invalid)')
    expect(host.textContent!.match(/running/g)).toHaveLength(1)
  })

  // Rows shaped exactly as the Claude adapter writes them (its items.rs, and tests/claude.rs's
  // three blocks of one message): a tool use's input streams as JSON before its started row.
  it("a tool use's streamed input is its input, never its output; its started row's input replaces it", () => {
    const delta = row('delta', { item: 'msg_3:2', of: 'input', text: '{"file_path":"a"}' })
    draw([delta])
    expect(host.querySelector('[data-tool] [data-input]')!.textContent).toBe('{"file_path":"a"}')
    expect(host.querySelector('[data-tool] [data-output]')).toBeNull()
    draw([
      delta,
      row('tool', { item: 'msg_3:2', call: 'toolu_1', tool: 'other', phase: 'started', title: 'Read', input: { file_path: 'a' } }),
      row('tool', { item: 'msg_3:2', call: 'toolu_1', tool: 'other', phase: 'completed', output: 'the text', error: false }),
    ])
    expect(host.querySelectorAll('[data-block]')).toHaveLength(2)
    expect(host.querySelectorAll('[data-tool]')[1]!.textContent).toContain('Read')
    expect(host.querySelector('[data-tool] [data-input]')!.textContent).toBe('{\n  "file_path": "a"\n}')
    expect(host.querySelector('[data-tool] [data-output]')!.textContent).toContain('the text')
    expect(host.querySelector('[data-tool] [data-output]')!.textContent).not.toContain('file_path')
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

  // The two blocks as the sidecar writes them, and `pictures`, its field that names their places (its
  // adapter's tests: a_picture_a_tool_returned…, t9_a_picture…).
  const sha256 = '0f'.repeat(32)
  const claude = { type: 'image', source: { type: 'base64', media_type: 'image/png', bytes: 353_280, sha256 } }
  const mcp = { type: 'image', mimeType: 'image/jpeg', bytes: 5000, sha256 }
  const output = () => [...host.querySelectorAll('[data-output] [data-plain]')].map(p => p.textContent!)
  const tool = (item: string, output: unknown, pictures?: unknown) => row('tool', { item, tool: 'other', phase: 'completed', output, ...(pictures === undefined ? {} : { pictures }) })
  const whole = (rows: ReturnType<typeof row>[]) => {
    draw(rows)
    for (const b of host.querySelectorAll<HTMLButtonElement>('[data-output] button')) act(() => b.click())
    return output().map(t => JSON.parse(t) as unknown)
  }

  it('a picture left to its row’s frame is a sentence in its place, in the page’s language', async () => {
    const rows = [
      tool('msg_1:0', [{ type: 'text', text: 'one' }, claude], [1]),
      tool('mcp_1', { content: [mcp], structuredContent: { content: [mcp] }, _meta: null }, [0]),
    ]
    expect(whole(rows)).toEqual([
      [{ type: 'text', text: 'one' }, 'a picture, PNG, 345 kB'],
      // Only in the list the sidecar takes them from: what else the result says stays.
      { content: ['a picture, JPEG, 4.9 kB'], structuredContent: { content: [mcp] }, _meta: null },
    ])
    try {
      // The unit's case is the browser's own, by the language.
      for (const [lang, said] of [['zh-CN', /^一张图片，PNG，345 kB$/i], ['ja', /^画像、PNG、345 kB$/i]] as const) {
        await act(() => i18n.changeLanguage(lang))
        expect(JSON.parse(output()[0]!)[1]).toMatch(said)
      }
    } finally {
      await act(() => i18n.changeLanguage('en'))
    }
  })

  it('a row whose pictures are drawn again unchanged works nothing out again', () => {
    const made = vi.spyOn(Intl, 'NumberFormat')
    try {
      const body = { item: 'a', tool: 'other', phase: 'completed', output: [mcp, mcp], pictures: [0, 1] }
      const items = [row('tool', body)]
      draw(items)
      expect(output()).toHaveLength(1)
      const first = made.mock.calls.length
      draw(items)
      expect(made.mock.calls.slice(first)).toEqual([])
      expect(JSON.parse(output()[0]!)).toEqual(['a picture, JPEG, 4.9 kB', 'a picture, JPEG, 4.9 kB'])
      // What did change is drawn: here the places named.
      draw([{ ...items[0]!, body: { ...body, pictures: [1] } }])
      expect(JSON.parse(output()[0]!)).toEqual([mcp, 'a picture, JPEG, 4.9 kB'])
    } finally {
      made.mockRestore()
    }
  })

  it('only the blocks the sidecar names are such pictures: what a tool said of one is drawn as it came', () => {
    // The same output with the field and without it, in both lists; a tool that gives a picture's
    // data about it and no picture; and one beside a picture that was taken out.
    expect(whole([tool('a', [claude], [0]), tool('b', [claude]), tool('c', { content: [mcp] }, [0]), tool('d', { content: [mcp] }), tool('e', [mcp]), tool('f', [claude, claude, mcp], [1])])).toEqual([
      ['a picture, PNG, 345 kB'], [claude], { content: ['a picture, JPEG, 4.9 kB'] }, { content: [mcp] }, [mcp], [claude, 'a picture, PNG, 345 kB', mcp],
    ])
  })

  it('a place named that holds no picture’s type and size is drawn as it came, and a type with its controls visible', () => {
    const strange = [null, 7, 'image', [], {}, { type: 'image', source: null }, { type: 'image', source: 'x' }, { ...mcp, mimeType: { toString: 1 } }, { ...mcp, bytes: '5000' }, { type: 'image', mimeType: 'image/png' }]
    expect(whole([
      tool('a', strange, strange.map((_, n) => n)),
      tool('b', { content: 'text' }, [0]),
      tool('c', [claude], 0),
      tool('d', [claude], [1, -1, '0', null]),
      tool('e', { content: [{ ...mcp, mimeType: 'image/<b>x</b>\u202e' }] }, [0]),
    ])).toEqual([strange, { content: 'text' }, [claude], [claude], { content: ['a picture, <B>X</B>⟨U+202E⟩, 4.9 kB'] }])
    expect(host.querySelector('[data-output] b')).toBeNull()
  })

  it('settles streamed parts where recorded, with input only at start and output only at completion', () => {
    n = 0
    const items = [
      row('delta', { item: 'c', of: 'input', text: 'ec' }),
      row('notice', { text: 'before' }),
      row('tool', codex.command('c', 'started')),
      row('delta', codex.outDelta('c', 'partial')),
      row('request', { kind: 'command', summary: 'allow?' }),
    ]
    draw(items)
    expect(host.lastElementChild!.textContent).toContain('partial')
    const done = row('tool', codex.command('c', 'completed', { exit: 1, output: 'whole' }))
    const both = [...items, done]
    expect(blockId(blocks(items).at(-1)!)).toBe(blockId(blocks(both).at(-1)!))
    draw(both)
    expect([...host.children].map(c => c.getAttribute('data-seq'))).toEqual(['2', '3', '5', '6'])
    expect(host.children[1]!.textContent).toContain('started')
    expect(host.children[1]!.querySelector('[data-input]')!.textContent).toBe('echo hi')
    expect(host.children[1]!.querySelector('[data-output]')).toBeNull()
    expect(host.children[3]!.querySelector('[data-input]')).toBeNull()
    expect(host.children[3]!.textContent).toContain('exit 1')
    expect(host.children[3]!.querySelector('[data-output]')!.textContent).toBe('whole')
    expect(host.textContent).not.toMatch(/partial|running|not reported/)
  })

  it('a tool whose turn ended without its end is not running', () => {
    draw([row('tool', codex.command('call_1', 'started')), row('turn', { phase: 'ended', how: 'interrupted' })])
    expect(host.textContent).not.toContain('running')
    expect(host.textContent).toContain('its end was not reported')
  })

  it.each([
    ['en', 'The machine is cut off.', 'The machine could not complete the read.', 'no frame of its own', 'a row that cannot be read'],
    ['zh-CN', '机器已断线。', '机器读取失败。', '没有自己的帧', '一行读不出来'],
    ['ja', 'マシンが切断されています。', 'マシンでの読み取りに失敗しました。', '固有のフレームなし', '読めない行'],
  ])('a raw frame distinguishes a cut, failure, an empty answer and a damaged one (%s)', async (lang, cut, failed, none, damaged) => {
    const previous = i18n.language
    try {
      await i18n.changeLanguage(lang)
      const refuse = (code: string) => new Refused(code === 'machine.read_failed' ? 503 : 422, { kind: code === 'machine.read_failed' ? 'unavailable' : 'invalid', code, params: { machine: 'far' }, message: 'unused' })
      const rows = ['a', 'b', 'c', 'd'].map(id => row('tool', codex.command(id, 'started')))
      vi.mocked(outputRow).mockRejectedValueOnce(refuse('machine.cut_off')).mockRejectedValueOnce(refuse('machine.read_failed')).mockResolvedValueOnce(rows[2])
        .mockResolvedValueOnce({ file: 'a', generation: 1, seq: rows[3]!.seq, unreadable: true })
      draw(rows)
      for (const button of host.querySelectorAll<HTMLButtonElement>('[data-raw-ask]')) await act(async () => button.click())
      expect([...host.querySelectorAll('[data-raw]')].map(r => r.textContent)).toEqual([cut, failed, none, damaged])
    } finally {
      await act(async () => void (await i18n.changeLanguage(previous)))
    }
  })

  it("a frame shown is its row's: a tool completed meanwhile offers its own", async () => {
    n = 0
    const started = row('tool', codex.command('call_1', 'started'))
    draw([started])
    await act(async () => host.querySelector<HTMLButtonElement>('[data-raw-ask]')!.click())
    expect(host.querySelector('[data-raw]')!.textContent).toBe('frame of 1')
    draw([started, row('tool', codex.command('call_1', 'completed', { exit: 0 }))])
    expect(host.querySelector('[data-raw]')?.textContent).toBe('frame of 1')
    await act(async () => host.querySelector<HTMLButtonElement>('[data-seq="2"] [data-raw-ask]')!.click())
    expect(host.querySelector('[data-seq="2"] [data-raw]')!.textContent).toBe('frame of 2')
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
