// The input box (page.md 7.1, 3.4 (b)): the send key sends and the box is free at once; the recipient
// chip and its picker; the line under the box; names typed; "#"; the draft kept per place.
import { act, Profiler, useState } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
// The parse the box loads when it first reads its text, loaded here: the waits below are for the box.
import type { Post } from '../api/conversation'
import * as api from '../api/conversation'
import { RowContext } from './Message'
import { Live } from '../api/live'
import type { Agent } from '../api/wire'
import { LiveContext } from '../api/useLive'
import { Composer, type Kind, type Place } from './Composer'
import { Outbox, Outboxes, OutboxesContext } from './outbox'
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

let host: HTMLDivElement, root: Root, sent: Post[], outbox: Outbox, outboxes: Outboxes, retried: number
beforeEach(() => {
  localStorage.clear()
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  sent = []
  retried = 0
  asked.names.splice(0)
  outbox = new Outbox(async p => void sent.push(p))
  outboxes = new Outboxes()
  let drafts = 0
  vi.stubGlobal('crypto', { randomUUID: () => `d${drafts++}` })
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
  vi.unstubAllGlobals()
})

const live = new Live({ hidden: () => false }, () => 0)
const draw = (p: Place = place, read = true, openThread?: (id: string) => void, o: { kind?: Kind; about?: string; talk?: { of: string; asker?: string } } = {}) =>
  act(async () =>
    root.render(
      <LiveContext.Provider value={live}>
        <RowContext.Provider value={{ openThread }}>
          <OutboxesContext.Provider value={outboxes}>
            <Composer kind={p.root === undefined ? 'topic' : 'write'} {...o} place={p} agents={{ byId: read ? new Map(byId) : undefined, error: undefined, retry: () => void retried++ }} outbox={outbox} />
          </OutboxesContext.Provider>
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
/** Picks files with the system's chooser. */
const attach = (...names: string[]) => act(async () => {
  const input = host.querySelector('[data-attach]') as HTMLInputElement
  Object.defineProperty(input, 'files', { value: names.map(n => new File(['x'], n)), configurable: true })
  input.dispatchEvent(new Event('change', { bubbles: true }))
})
/** Presses `k` in the box; whether the browser's own action (a new line, a move) was let through. */
async function key(k: string, o: KeyboardEventInit = {}) {
  let free = true
  await act(async () => void (free = box().dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...o }))))
  return free
}
const send = () => key('Enter', { ctrlKey: true })
const button = () => host.querySelector<HTMLButtonElement>('[data-send]')!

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
    await send()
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
    await send()
    if (why === 'typing' || why === 'newer') await type('second')
    if (why === 'newer') await send()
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
          <OutboxesContext.Provider value={outboxes}><Composer kind={thread === undefined ? 'topic' : 'write'} key={thread ?? ''} place={{ ...place, root: thread }} agents={{ byId, error: undefined, retry: () => {} }} outbox={outbox} /></OutboxesContext.Provider>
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
    await send()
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
    await send()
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
      await act(async () => {})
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
            <OutboxesContext.Provider value={outboxes}><Composer kind="topic" place={place} agents={{ byId, error: undefined, retry: () => {} }} outbox={outbox} /></OutboxesContext.Provider>
          </Profiler>
        </LiveContext.Provider>,
      ))
      await type('ask @worker-3 about i99')
      act(() => { vi.advanceTimersByTime(250) })
      await act(async () => {})
      expect(hints()).toBe('i99')
      empty.length = 0
      box().select()
      await typeAtCaret('')
      expect(empty[0]).toBeNull()
      expect(host.querySelector('[data-under]')).toBeNull()
      await typeAtCaret('i')
      expect(hints()).toBeNull()
      await typeAtCaret('88')
      expect(hints()).toBeNull()
      act(() => { vi.advanceTimersByTime(250) })
      await act(async () => {})
      expect(hints()).toBe('i88')
    } finally {
      vi.useRealTimers()
    }
  })

  it.each([['Cmd', { metaKey: true }], ['Ctrl', { ctrlKey: true }]])('%s+Enter sends, once', async (_, held) => {
    await draw()
    await type('one message')
    expect(await key('Enter', held)).toBe(false)
    await flush()
    expect(sent.map(p => p.text)).toEqual(['one message'])
    expect(box().value).toBe('')
  })

  it.each([['Enter', {}], ['Shift+Enter', { shiftKey: true }]])('%s breaks the line and sends nothing', async (_, held) => {
    await draw()
    await type('two lines')
    expect(await key('Enter', held)).toBe(true)
    await flush()
    expect(outbox.snapshot()).toEqual([])
    expect(box().value).toBe('two lines')
  })

  // While it composes, and the key that ends it in WebKit: `isComposing` false by then, `keyCode` 229.
  describe.each([['composing', { isComposing: true }], ['ending its composition in WebKit', { keyCode: 229 }]])('a key of an input method, %s', (_, its) => {
    it('sends nothing', async () => {
      await draw()
      await type('安排')
      for (const held of [{}, { metaKey: true }, { ctrlKey: true }]) expect(await key('Enter', { ...its, ...held })).toBe(true)
      await flush()
      expect(outbox.snapshot()).toEqual([])
      expect(box().value).toBe('安排')
    })

    it('neither moves, picks nor closes in the "#" list', async () => {
      await draw()
      await type('see #')
      await flush()
      const on = () => host.querySelector('[data-completion] [aria-selected="true"]')?.textContent
      for (const k of ['ArrowDown', 'ArrowUp', 'Enter', 'Tab', 'Escape']) {
        expect(await key(k, its), k).toBe(true)
        expect(on(), k).toBe('i14#5 conflict hint')
        expect(box().value, k).toBe('see #')
      }
    })
  })

  it.each([['MacIntel', 'Send⌘↵'], ['Win32', 'SendCtrl+Enter']])('the button says which keys send, as the keyboard of %s names them', async (platform, words) => {
    vi.stubGlobal('navigator', { ...navigator, platform })
    await draw()
    expect(button().textContent).toBe(words)
  })

  it('what it is for stands over the field: in a channel the place and "New topic", and nothing in the field or under it', async () => {
    await draw(place, true, undefined, { about: 'i14 offline' })
    expect(host.querySelector('[data-about]')!.textContent).toBe('i14 offlineNew topic')
    expect([box().placeholder, box().getAttribute('aria-label'), host.querySelector('[data-under]')]).toEqual(['', 'New topic', null])
    await type('hello')
    await act(async () => button().click())
    await flush()
    expect([sent.map(p => p.text), box().value, document.activeElement === box()]).toEqual([['hello'], '', true])
  })

  it.each([['ask', 'Ask', 'Ask teamlead', 'Ask worker-3'], ['reply', 'Reply', 'Reply to teamlead', 'Reply to worker-3'], ['write', 'Write', 'Write to teamlead', 'Write to worker-3']] as const)('in a thread, %s: the field says who gets it, as the user picks them, and the button has the word', async (kind, word, line, other) => {
    await draw({ ...place, root: 'r1' }, true, undefined, { kind, about: 'i14#5 conflict hint' })
    expect(host.querySelector('[data-about]')!.textContent).toBe('i14#5 conflict hint')
    expect([box().placeholder, box().getAttribute('aria-label'), button().firstChild!.textContent]).toEqual([line, line, word])
    await type('@')
    await act(async () => (document.querySelector('[data-pick="agent:w3"]') as HTMLButtonElement).click())
    expect(box().placeholder).toBe(other)
  })

  it('sends as the text resolves, and the box is free at once', async () => {
    await draw()
    await type('fix i14#5 with @worker-3')
    await send()
    await flush()
    expect(sent).toEqual([{ to: { channel: 'intent', id: 'i1', root: undefined }, recipient: undefined, text: `fix <#task:${T}> with <@agent:w3>`, draft: 'd0', files: [] }])
    // Drawn from the draft, as typed, "not delivered", to the channel's owner.
    expect(outbox.snapshot()[0]!.message).toMatchObject({ id: 'draft:d0', text: 'fix i14#5 with @worker-3', recipient: 'teamlead', delivery: { word: 'not_delivered' } })
    expect(box().value).toBe('')
    await type('and then')
    await send()
    await flush()
    expect(sent.map(p => p.draft)).toEqual(['d0', 'd1'])
  })

  it('the send key hands the text over at once, while its names are still being looked up: a second press posts nothing more, and what is typed meanwhile stays', async () => {
    let answer!: () => void
    asked.late = new Promise(ok => (answer = ok))
    await draw()
    await type('see i14#5')
    await send()
    expect(box().value).toBe('')
    await send()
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
    await send()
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
    await send()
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
    expect(under.firstChild!.textContent).toBe('worker-3, named in the text, does not get it')
    expect(under.querySelector('[data-unresolved]')!.textContent).toBe('i99 is not an intent of this project; it is sent as written')
    await send()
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
    await send()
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
    await attach('shot.png')
    expect(host.querySelector('[data-attached]')!.textContent).toContain('shot.png')
    await send()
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

describe('the files attached and not sent', () => {
  const names = () => [...host.querySelectorAll('[data-attached] > *')].map(f => f.firstElementChild!.textContent)
  /** Whether the browser would ask before the page is left. */
  const asks = () => !window.dispatchEvent(new Event('beforeunload', { cancelable: true }))
  const there: Place = { ...place, root: 'r1' }
  // The page's own goes with the page.
  beforeEach(() => void vi.spyOn(window, 'addEventListener'))
  afterEach(() => {
    for (const [what, on] of vi.mocked(window.addEventListener).mock.calls) if (what === 'beforeunload') window.removeEventListener(what, on as () => void)
    vi.restoreAllMocks()
  })

  it('stay with the draft of their conversation as its text does, and are in no other; taken off or sent, they are gone', async () => {
    await draw()
    await type('see these')
    await attach('one.png', 'two.png')
    const go = async (p: Place) => {
      await act(async () => root.render(<></>))
      await draw(p)
    }
    await go(there)
    expect(names()).toEqual([])
    await attach('three.png')
    await go({ project: 'other' })
    expect(names()).toEqual([])
    await go(place)
    expect([box().value, names()]).toEqual(['see these', ['one.png', 'two.png']])
    await act(async () => host.querySelector<HTMLButtonElement>('[aria-label="Remove one.png"]')!.click())
    await go(there)
    await go(place)
    expect(names()).toEqual(['two.png'])
    await send()
    await flush()
    expect(sent.map(p => p.files.map(f => f.name))).toEqual([['two.png']])
    await go(there)
    expect(names()).toEqual(['three.png'])
    await go(place)
    expect([box().value, names()]).toEqual(['', []])
  })

  it('while there are some the browser asks before the page is left, and no more once the last is taken off or sent', async () => {
    await draw()
    expect(asks()).toBe(false)
    await attach('one.png')
    await act(async () => root.render(<></>))
    expect(asks()).toBe(true)
    await draw()
    await act(async () => host.querySelector<HTMLButtonElement>('[aria-label="Remove one.png"]')!.click())
    expect(asks()).toBe(false)
    await attach('two.png')
    await type('here')
    expect(asks()).toBe(true)
    await send()
    await flush()
    expect(asks()).toBe(false)
  })

  it('are written nowhere: of a reload the text is left alone', async () => {
    await draw()
    await type('see this')
    await attach('one.png')
    expect(JSON.stringify({ ...localStorage, ...sessionStorage })).not.toContain('one.png')
    await act(async () => root.render(<></>))
    outboxes = new Outboxes()
    await draw()
    expect([box().value, names()]).toEqual(['see this', []])
  })
})

describe("the Talk's box on a page of one thing (5.4)", () => {
  const t1 = { ...place, root: 'r1' }
  const draft = async (p: Place, talk?: { of: string; asker?: string }) => {
    await act(async () => root.render(<></>))
    await draw(p, true, undefined, { kind: 'ask', talk })
  }
  const foot = () => host.querySelector('[data-foot-line]')!.classList.contains('hidden') ? 'folded' : 'open'

  it('has a draft of its own, text and files, by what the page is of: none writes over another, nor over the conversation beside it', async () => {
    await draft(t1, { of: 'q1' })
    await type('of the first')
    await attach('first.png')
    await draft(t1, { of: 'q2' })
    expect([box().value, host.querySelector('[data-attached]')]).toEqual(['', null])
    await type('of the second')
    await draft(t1)
    expect([box().value, host.querySelector('[data-attached]')]).toEqual(['', null])
    await type('beside')
    await draft(t1, { of: 'q1' })
    expect([box().value, host.querySelector('[data-attached]')!.textContent]).toEqual(['of the first', expect.stringContaining('first.png')])
    await send()
    await flush()
    // What is posted goes to the thread as ever.
    expect(sent.map(p => [p.to.root, p.text, p.files.length])).toEqual([['r1', 'of the first', 1]])
  })

  it('goes to who asked, by their id; to another, once the user picks them, a role too', async () => {
    await draft(t1, { of: 'q1', asker: 'w3' })
    expect([box().placeholder, host.querySelector('[data-recipient-chip]')!.textContent]).toEqual(['Ask worker-3', '→ worker-3'])
    await type('why?')
    await send()
    await type('@')
    await act(async () => (document.querySelector('[data-pick=""]') as HTMLButtonElement).click())
    expect(box().placeholder).toBe('Ask teamlead')
    await type('and you?')
    await send()
    await flush()
    expect(sent.map(p => p.recipient)).toEqual(['agent:w3', 'teamlead'])
  })

  it('is one line, and opens with the keyboard in it; left empty it is one line again, left with words or a file it is not', async () => {
    await draft(t1, { of: 'q1' })
    expect(foot()).toBe('folded')
    act(() => box().focus())
    expect(foot()).toBe('open')
    act(() => box().blur())
    expect(foot()).toBe('folded')
    act(() => box().focus())
    await attach('one.png')
    act(() => box().blur())
    expect(foot()).toBe('open')
    await act(async () => host.querySelector<HTMLButtonElement>('[aria-label="Remove one.png"]')!.click())
    await type('words')
    act(() => box().blur())
    expect(foot()).toBe('open')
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
              <OutboxesContext.Provider value={outboxes}><Composer kind="topic" place={place} agents={{ byId, error: undefined, retry: () => {} }} outbox={outbox} /></OutboxesContext.Provider>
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
