// The input box (page.md 7.1, 3.4 (b)): Enter sends and the box is free at once; the recipient
// chip and its picker; the line under the box; names typed; "#"; the draft kept per place.
import { act, Profiler, useState } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
// The parse the box loads when it first reads its text, loaded here: the waits below are for the box.
import '@/content/proseSpans'
import type { Post } from '../api/conversation'
import * as api from '../api/conversation'
import { RowContext } from './Message'
import { Live } from '../api/live'
import type { Agent } from '../api/wire'
import { LiveContext } from '../api/useLive'
import { Composer, type Place } from './Composer'
import { Outbox } from './outbox'
;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

vi.mock('../api/conversation', () => ({ post: vi.fn() }))

const T = 'aaaaaaaa-0000-7000-8000-000000000001'
const asked = vi.hoisted(() => ({ agents: 0, agentsDown: false, names: [] as string[][], late: null as Promise<void> | null, intents: null as Promise<void> | null, sidebar: 0 }))
vi.mock('../api/calls', async () => ({
  liveAgents: async () => {
    asked.agents++
    if (asked.agentsDown) throw new (await import('../api/client')).Unreachable('down')
    return [agent('w3', 'worker-3')]
  },
  closedAgents: async () => [agent('w4', 'worker-4', { state: 'closed' })],
  names: async (_: string, typed: string[]) => {
    asked.names.push(typed)
    await asked.late
    return typed.map(n => (n === 'i14#5' ? { name: n, kind: 'task', id: T, title: 't' } : { name: n, kind: 'not_here' }))
  },
  tasks: async () => [{ id: T, intent: 'i1', no: 5, title: 'conflict hint' }],
  sidebar: async () => {
    asked.sidebar++
    await asked.intents
    return { items: [{ id: 'i1', no: 14, title: 'offline' }], ended: 0, others_need: 0 }
  },
}))

const agent = (id: string, name: string, o: Partial<Agent> = {}): Agent => ({
  id, machine: 'm', project: 'p', intent: 'i1', role: 'worker', name, harness: 'codex', model: null, generation: 1, turn: 0, state: 'idle', state_since_ms: 0,
  unusable_reason: null, unusable_since_ms: null, started_by: null, start_error: null, runs_model: null, runs_version: null, closed_generation: null, blind: null, start_again: false, situation: { row: 'idle' }, ...o,
})
const byId = new Map([
  ['w3', agent('w3', 'worker-3')],
  ['w4', agent('w4', 'worker-4', { state: 'closed' })],
  ['w5', agent('w5', 'worker-5', { blind: 't9' })],
])
const place: Place = { project: 'p', intent: 'i1', intentNo: 'i14' }

let host: HTMLDivElement, root: Root, sent: Post[], outbox: Outbox, retried: number
beforeEach(() => {
  localStorage.clear()
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  sent = []
  retried = 0
  asked.names.splice(0)
  outbox = new Outbox(async p => void sent.push(p))
  let drafts = 0
  vi.stubGlobal('crypto', { randomUUID: () => `d${drafts++}` })
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
  vi.unstubAllGlobals()
})

const live = new Live({ hidden: () => false }, () => 0)
const draw = (p: Place = place, read = true, openThread?: (id: string) => void) =>
  act(async () =>
    root.render(
      <LiveContext.Provider value={live}>
        <RowContext.Provider value={{ openThread }}>
          <Composer place={p} agents={{ byId: read ? new Map(byId) : undefined, error: undefined, retry: () => void retried++ }} outbox={outbox} />
        </RowContext.Provider>
      </LiveContext.Provider>,
    ),
  )
const box = () => host.querySelector('[data-box]') as HTMLTextAreaElement
const flush = () => act(async () => await new Promise(r => setTimeout(r, 300)))

const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!
/** Types `value` into the box as the browser would: the value set, then an input event. */
async function type(value: string) {
  await act(async () => {
    set.call(box(), value)
    box().setSelectionRange(value.length, value.length)
    box().dispatchEvent(new Event('input', { bubbles: true }))
  })
}
/** Types `s` where the box's caret is, as the browser would. */
async function typeAtCaret(s: string) {
  await act(async () => {
    const b = box()
    const at = b.selectionStart
    set.call(b, b.value.slice(0, at) + s + b.value.slice(b.selectionEnd))
    b.setSelectionRange(at + s.length, at + s.length)
    b.dispatchEvent(new Event('input', { bubbles: true }))
  })
}
const key = (k: string, o: KeyboardEventInit = {}) => act(async () => void box().dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...o })))

describe('opening a new channel post', () => {
  const opened: string[] = []
  const enter = (id: string) => void opened.push(id)
  const receipt = (id: string) => ({ message: { id } } as Awaited<ReturnType<typeof api.post>>)
  const pending = () => {
    let resolve!: (v: ReturnType<typeof receipt>) => void
    let reject!: (e: Error) => void
    const promise = new Promise<ReturnType<typeof receipt>>((ok, no) => { resolve = ok; reject = no })
    vi.mocked(api.post).mockReturnValueOnce(promise)
    return { resolve, reject }
  }
  beforeEach(() => {
    vi.mocked(api.post).mockReset()
    opened.length = 0
    outbox = new Outbox()
  })

  it.each(['post', 'list', 'receipt without a read'])('opens once at the first confirmation from the %s', async first => {
    const reply = pending()
    await draw(place, true, enter)
    await type('new topic')
    await key('Enter')
    expect(opened).toEqual([])
    const { message, draft } = outbox.snapshot()[0]!
    const list = () => act(async () => outbox.written([{ ...message, draft, id: 'written' }]))
    const post = () => act(async () => reply.resolve(first === 'receipt without a read'
      ? { written: { message: 'written' }, not_read: { refused: { kind: 'fault', code: 'fault', message: 'read failed', params: {} } } }
      : receipt('written')))
    await (first === 'list' ? list() : post())
    expect(opened).toEqual(['written'])
    await (first === 'list' ? post() : list())
    expect(opened).toEqual(['written'])
  })

  it.each(['typing', 'leaving', 'thread', 'failure', 'newer'])('does not take the reader away after %s', async why => {
    const reply = pending()
    vi.mocked(api.post).mockResolvedValue(receipt('next'))
    await draw(why === 'thread' ? { ...place, root: 'root' } : place, true, enter)
    await type('first')
    await key('Enter')
    if (why === 'typing' || why === 'newer') await type('second')
    if (why === 'newer') await key('Enter')
    if (why === 'leaving') await act(async () => root.render(null))
    await act(async () => {
      if (why === 'failure') reply.reject(new Error('refused'))
      else reply.resolve(receipt('first'))
    })
    expect(opened).toEqual(why === 'newer' ? ['next'] : [])
    if (why === 'typing') expect(box().value).toBe('second')
    if (why === 'failure') expect(outbox.snapshot()[0]!.state).toBe('refused')
  })

  /** The channel's box and, once it is opened, its new thread's box in its place, as the right column draws them. */
  function Column() {
    const [thread, setThread] = useState<string>()
    return (
      <LiveContext.Provider value={live}>
        <button type="button" data-elsewhere="" />
        <RowContext.Provider value={{ openThread: thread === undefined ? setThread : undefined }}>
          <Composer key={thread ?? ''} place={{ ...place, root: thread }} agents={{ byId, error: undefined, retry: () => {} }} outbox={outbox} />
        </RowContext.Provider>
      </LiveContext.Provider>
    )
  }

  it('takes the focus into the thread, its caret after a draft that is there', async () => {
    const reply = pending()
    localStorage.setItem(`wr.next.draft:intent:${place.intent}:written`, JSON.stringify({ text: 'kept', to: null }))
    await act(async () => root.render(<Column />))
    const channel = box()
    channel.focus()
    await type('first')
    await key('Enter')
    await act(async () => reply.resolve(receipt('written')))
    expect(box()).not.toBe(channel)
    expect(document.activeElement).toBe(box())
    expect([box().value, box().selectionStart, box().selectionEnd]).toEqual(['kept', 4, 4])
  })

  it('leaves the focus where the reader has put it', async () => {
    const reply = pending()
    await act(async () => root.render(<Column />))
    const channel = box()
    channel.focus()
    await type('first')
    await key('Enter')
    const elsewhere = host.querySelector<HTMLElement>('[data-elsewhere]')!
    elsewhere.focus()
    await act(async () => reply.resolve(receipt('written')))
    expect(box()).not.toBe(channel)
    expect(document.activeElement).toBe(elsewhere)
  })
})

describe('the input box', () => {
  it('reading the same agents again does not postpone the hints for the draft', async () => {
    vi.useFakeTimers()
    try {
      await draw()
      await type('ask @worker-3 about i99')
      // A fresh agent list at 200 ms, before the 250 ms lookup for this edit.
      act(() => { vi.advanceTimersByTime(200) })
      await draw()
      act(() => { vi.advanceTimersByTime(50) })
      await act(async () => { await vi.dynamicImportSettled() })
      expect(host.querySelector('[data-unresolved="i99"]')).not.toBeNull()
      expect(host.querySelector('[data-under]')!.textContent).toContain('worker-3')
    } finally {
      vi.useRealTimers()
    }
  })

  it('selecting all and deleting clears hints on the first empty render and keeps them gone on retyping', async () => {
    vi.useFakeTimers()
    try {
      const hints = () => host.querySelector<HTMLElement>('[data-unresolved]')?.dataset.unresolved ?? null
      const empty: (string | null)[] = []
      await act(async () => root.render(
        <LiveContext.Provider value={live}>
          <Profiler id="box" onRender={() => { if (box().value === '') empty.push(hints()) }}>
            <Composer place={place} agents={{ byId, error: undefined, retry: () => {} }} outbox={outbox} />
          </Profiler>
        </LiveContext.Provider>,
      ))
      await type('ask @worker-3 about i99')
      act(() => { vi.advanceTimersByTime(250) })
      await act(async () => { await vi.dynamicImportSettled() })
      expect(hints()).toBe('i99')
      empty.length = 0
      box().select()
      await typeAtCaret('')
      expect(empty[0]).toBeNull()
      expect(host.querySelector('[data-under]')!.textContent).not.toContain('worker-3')
      await typeAtCaret('i')
      expect(hints()).toBeNull()
      await typeAtCaret('88')
      expect(hints()).toBeNull()
      act(() => { vi.advanceTimersByTime(250) })
      await act(async () => { await vi.dynamicImportSettled() })
      expect(hints()).toBe('i88')
    } finally {
      vi.useRealTimers()
    }
  })

  it('a prose import rejected after another edit leaves no error on the new text', async () => {
    let started!: () => void, fail!: () => void
    const loading = new Promise<void>(ok => { started = ok })
    vi.doMock('@/content/proseSpans', () => new Promise<never>((_, reject) => {
      fail = () => reject(new Error('parser unavailable'))
      started()
    }))
    vi.useFakeTimers()
    try {
      await draw()
      await type('first draft')
      act(() => { vi.runOnlyPendingTimers() })
      await loading
      await type('second draft')
      await act(async () => {
        fail()
        await vi.dynamicImportSettled()
      })
      expect(host.querySelector('[role=alert]')).toBeNull()
      expect(box().value).toBe('second draft')
    } finally {
      vi.doUnmock('@/content/proseSpans')
      vi.useRealTimers()
    }
  })

  it('a failed prose import clears old hints, keeps the draft and leaves the next edit free to load it', async () => {
    const readHints = async () => {
      act(() => { vi.runOnlyPendingTimers() })
      await act(async () => { await vi.dynamicImportSettled() })
    }
    vi.useFakeTimers()
    try {
      await draw()
      await type('ask @worker-3')
      await readHints()
      const hints = () => host.querySelector('[data-under]')!.textContent
      expect(hints()).toContain('worker-3')

      vi.doMock('@/content/proseSpans', () => { throw new Error('parser unavailable') })
      await type('new draft')
      await readHints()
      expect(host.querySelector('[role=alert]')).not.toBeNull()
      expect(hints()).not.toContain('worker-3')
      expect(box().value).toBe('new draft')

      vi.doUnmock('@/content/proseSpans')
      await type('ask @worker-4')
      await readHints()
      expect(host.querySelector('[role=alert]')).toBeNull()
      expect(hints()).toContain('worker-4')
    } finally {
      vi.doUnmock('@/content/proseSpans')
      vi.useRealTimers()
    }
  })

  it('Enter sends, as the text resolves, and the box is free at once; Shift+Enter does not send', async () => {
    await draw()
    await type('fix i14#5 with @worker-3')
    await key('Enter', { shiftKey: true })
    expect(outbox.snapshot()).toHaveLength(0)
    await key('Enter')
    await flush()
    expect(sent).toEqual([{ to: { channel: 'intent', id: 'i1', root: undefined }, recipient: undefined, text: `fix <#task:${T}> with <@agent:w3>`, draft: 'd0', files: [] }])
    // Drawn from the draft, as typed, "not delivered", to the channel's owner.
    expect(outbox.snapshot()[0]!.message).toMatchObject({ id: 'draft:d0', text: 'fix i14#5 with @worker-3', recipient: 'teamlead', delivery: { word: 'not_delivered' } })
    expect(box().value).toBe('')
    await type('and then')
    await key('Enter')
    await flush()
    expect(sent.map(p => p.draft)).toEqual(['d0', 'd1'])
  })

  it('Enter hands the text over at once, while its names are still being looked up: a second Enter posts nothing more, and what is typed meanwhile stays', async () => {
    let answer!: () => void
    asked.late = new Promise(ok => (answer = ok))
    await draw()
    await type('see i14#5')
    await key('Enter')
    expect(box().value).toBe('')
    await key('Enter')
    await type('next one')
    await act(async () => answer())
    await flush()
    expect(sent.map(p => [p.draft, p.text])).toEqual([['d0', `see <#task:${T}>`]])
    expect(box().value).toBe('next one')
    asked.late = null
  })

  it('agents the box could not read are not none: the post reads them when it is made, and is held, not sent, while they cannot be read', async () => {
    asked.agentsDown = true
    asked.agents = 0
    await draw(place, false)
    await type('ask @worker-3')
    await key('Enter')
    await flush()
    expect(sent).toEqual([])
    expect(outbox.snapshot().map(i => i.state)).toEqual(['held'])
    asked.agentsDown = false
    await act(async () => outbox.again('d0'))
    await flush()
    expect(sent.map(p => p.text)).toEqual(['ask <@agent:w3>'])
    expect(asked.agents).toBe(2)
  })

  it('a text with no "@" depends on no list of agents: with them unreadable, it is posted once', async () => {
    asked.agentsDown = true
    asked.agents = 0
    await draw(place, false)
    await type('plain text without names')
    await key('Enter')
    await flush()
    expect(sent.map(p => p.text)).toEqual(['plain text without names'])
    expect(asked.agents).toBe(0)
    asked.agentsDown = false
  })

  it('says who gets the message, that an agent named in the text does not, and that a name it cannot resolve is sent as written', async () => {
    await draw()
    await type('@worker-3 should look at i99, not worker-3')
    await flush()
    const under = host.querySelector('[data-under]')!
    expect(under.textContent).toContain('Goes to teamlead; worker-3, named in the text, does not get it')
    expect(under.querySelector('[data-unresolved]')!.textContent).toBe('i99 is not an intent of this project; it is sent as written')
    await key('Enter')
    await flush()
    expect(sent[0]!.text).toBe('<@agent:w3> should look at i99, not worker-3')
  })

  it.each([
    ['project', { project: 'p' }, 'manager', ['']],
    ['intent', place, 'teamlead', ['', 'manager', 'agent:w3', 'agent:w4', 'agent:w5']],
  ] as const)('lists the %s owner only as the default recipient', async (_, channel, owner, choices) => {
    await draw(channel)
    await type('@')
    const items = [...document.querySelectorAll<HTMLButtonElement>('[data-picker] [data-pick]')]
    expect(items[0].textContent).toBe(`to the ${owner}`)
    expect(items.map(item => item.dataset.pick)).toEqual(choices)
  })

  it('"@" as the first thing opens the picker (read again); a closed worker and a blind one outside its thread are greyed with why', async () => {
    await draw()
    await type('@')
    expect(box().value).toBe('')
    expect(retried).toBe(1)
    const pick = (k: string) => document.querySelector(`[data-pick="${k}"]`) as HTMLButtonElement
    expect(pick('agent:w4').disabled).toBe(true)
    expect(pick('agent:w4').textContent).toContain('closed')
    expect(pick('agent:w5').title).toBe("not visible to it: it sees only its review's thread")
    expect(pick('agent:w3').textContent).toBe('worker-3idle')
    await act(async () => pick('agent:w3').click())
    expect(host.querySelector('[data-recipient-chip]')!.textContent).toBe('→ worker-3')
    await type('hello')
    await key('Enter')
    await flush()
    expect(sent[0]!.recipient).toBe('agent:w3')
  })

  it('a blind worker can be picked in its own task\'s thread', async () => {
    await draw({ ...place, root: 'r9', task: 't9' })
    await type('@')
    expect((document.querySelector('[data-pick="agent:w5"]') as HTMLButtonElement).disabled).toBe(false)
  })

  it('"#" opens the completion: the open intent\'s tasks, then the project\'s intents; a bare Enter picks; Shift+Enter is a new line', async () => {
    await draw()
    await type('see #')
    await flush()
    const options = [...host.querySelectorAll('[data-completion] [role="option"]')].map(o => o.textContent)
    expect(options).toEqual(['i14#5 conflict hint', 'i14 offline'])
    await key('Enter', { shiftKey: true })
    expect(box().value).toBe('see #')
    await key('ArrowDown')
    await key('Enter')
    expect(box().value).toBe('see i14 ')
    expect(sent).toEqual([])
  })

  it('a pick puts the caret after the name in the same change as the text: a letter typed before the next frame lands there', async () => {
    // The page's frames run when the test says: the next one only after the first letter.
    const frames: FrameRequestCallback[] = []
    vi.stubGlobal('requestAnimationFrame', (f: FrameRequestCallback) => frames.push(f))
    await draw()
    // "#" typed in the middle of the text, the caret after it.
    await act(async () => {
      set.call(box(), 'see # later')
      box().setSelectionRange(5, 5)
      box().dispatchEvent(new Event('input', { bubbles: true }))
    })
    await flush()
    await key('Enter')
    expect(box().value).toBe('see i14#5  later')
    await typeAtCaret('a')
    await act(async () => frames.splice(0).forEach(f => f(0)))
    await typeAtCaret('nd')
    expect(box().value).toBe('see i14#5 and later')
  })

  it('"#" draws the tasks without waiting for the slower read of the intents', async () => {
    let answer!: () => void
    asked.intents = new Promise(ok => (answer = ok))
    await draw()
    await type('#')
    await flush()
    const options = () => [...host.querySelectorAll('[data-completion] [role="option"]')].map(o => o.textContent)
    expect(options()).toEqual(['i14#5 conflict hint'])
    await act(async () => answer())
    await flush()
    expect(options()).toEqual(['i14#5 conflict hint', 'i14 offline'])
    asked.intents = null
  })

  it('"#" opened again while a read is on its way takes its answer: never two reads of a list at once', async () => {
    let answer!: () => void
    asked.intents = new Promise(ok => (answer = ok))
    asked.sidebar = 0
    await draw()
    await type('#')
    await key('Escape')
    await type('')
    await type('#')
    await flush()
    expect(asked.sidebar).toBe(1)
    await act(async () => answer())
    await flush()
    expect([...host.querySelectorAll('[data-completion] [role="option"]')].map(o => o.textContent)).toEqual(['i14#5 conflict hint', 'i14 offline'])
    asked.intents = null
  })

  it('a post always has a text: files alone are refused, and nothing is sent', async () => {
    await draw()
    await act(async () => {
      const input = host.querySelector('[data-attach]') as HTMLInputElement
      Object.defineProperty(input, 'files', { value: [new File(['x'], 'shot.png')], configurable: true })
      input.dispatchEvent(new Event('change', { bubbles: true }))
    })
    expect(host.querySelector('[data-attached]')!.textContent).toContain('shot.png')
    await key('Enter')
    expect(host.querySelector('[data-problem]')!.textContent).toBe('A message needs a text, files or not.')
    expect(outbox.snapshot()).toEqual([])
  })

  it('keeps the draft and the recipient per place across a reload', async () => {
    await draw()
    await type('half a thought')
    act(() => root.unmount())
    root = createRoot(host)
    await draw()
    expect(box().value).toBe('half a thought')
    act(() => root.unmount())
    root = createRoot(host)
    await draw({ ...place, root: 'r1' })
    expect(box().value).toBe('')
  })
})

describe('the open box, as the code view reaches it (5.2)', () => {
  it('while drawn it is the open one: a text added goes after a blank line, takes the focus and is kept as the draft; gone, there is none', async () => {
    const { OpenBox, OpenBoxContext } = await import('./openBox')
    const open = new OpenBox()
    const drawIn = () =>
      act(async () =>
        root.render(
          <LiveContext.Provider value={live}>
            <OpenBoxContext.Provider value={open}>
              <Composer place={place} agents={{ byId, error: undefined, retry: () => {} }} outbox={outbox} />
            </OpenBoxContext.Provider>
          </LiveContext.Provider>,
        ),
      )
    await drawIn()
    await act(async () => open.now()!('`a.txt` L2\n```txt\ntwo\n```'))
    expect(box().value).toBe('`a.txt` L2\n```txt\ntwo\n```')
    await type('see this\n')
    await act(async () => open.now()!('`b.txt`'))
    await act(async () => new Promise(r => requestAnimationFrame(() => r(undefined))))
    expect(box().value).toBe('see this\n\n`b.txt`')
    expect(document.activeElement).toBe(box())
    expect(box().selectionStart).toBe(box().value.length)
    expect(localStorage.getItem(Object.keys(localStorage).find(k => k.includes('draft'))!)).toContain('`b.txt`')
    await act(async () => root.render(<></>))
    expect(open.now()).toBeNull()
  })
})
