// What the input box sends (page.md 3.4 (b), 7.1, 14.2) and how a post is held and sent again
// (outbox.ts).
import { describe, expect, it, vi } from 'vitest'
import { Unreachable } from '../api/client'
import type { Post } from '../api/conversation'
import type { Message } from '../api/messages'
import type { Resolution } from '../api/wire'
import { proseSpans } from '@/content/proseSpans'
import { namedAgents, outgoing, problem, typedNames, written } from './compose'
import { Outbox, Outboxes, pendingId, sentSince, type Pending } from './outbox'

const T = 'aaaaaaaa-0000-7000-8000-000000000001'
const I = 'bbbbbbbb-0000-7000-8000-000000000002'
const W = 'cccccccc-0000-7000-8000-000000000003'
const resolved = new Map<string, Resolution>([
  ['i14#5', { name: 'i14#5', kind: 'task', id: T, title: 't' }],
  ['i14', { name: 'i14', kind: 'intent', id: I, title: 'i' }],
  ['i99', { name: 'i99', kind: 'not_here' }],
])
const agents = [
  { id: W, name: 'worker-3' },
  { id: 'w12', name: 'worker-12' },
]

// Names are found in prose only: the text of the Markdown parse outside links and code, as the
// renderer draws its chips (content/inProse.ts).
const typed = (text: string) => typedNames(text, proseSpans(text)).map(f => f.written)
const named = (text: string) => namedAgents(text, proseSpans(text), agents).map(a => a.written)
const sent = (text: string) => outgoing(text, proseSpans(text), resolved, agents)

describe('names typed', () => {
  it('finds i14 and i14#5 as words in prose, not in a path, a longer word or a reference', () => {
    expect(typed('see i14#5 and i14, not ai14 or i14x or src/i14, last i3')).toEqual(['i14#5', 'i14', 'i3'])
  })

  it('never in code of any form, nor in a link', () => {
    const code = 'a `i14#5` b\n\n```\ni14\n```\n\n~~~sh\ni14#5\n~~~\n\n    i14\n\nsee https://example.org/i14 and [i14](https://example.org/x) then i3'
    expect(typed(code)).toEqual(['i3'])
    expect(sent('~~~\ni14#5\n~~~\n')).toBe('~~~\ni14#5\n~~~\n')
  })

  it('sends a task as its reference and an intent as its bare id; a name that resolves to nothing as written', () => {
    expect(sent('do i14#5 of i14, not i99')).toBe(`do <#task:${T}> of ${I}, not i99`)
  })

  it('an agent is named only by "@" and its name (a bare name is text), the longer name first; never in code or a link', () => {
    expect(named('ask @worker-3 and @worker-12; not @worker-30, worker-3 or `@worker-3`')).toEqual(['@worker-3', '@worker-12'])
    expect(sent('ask @worker-3 about i14#5')).toBe(`ask <@agent:${W}> about <#task:${T}>`)
    expect(sent('see https://example.org/@worker-3 and https://example.org/worker-3')).toBe('see https://example.org/@worker-3 and https://example.org/worker-3')
    expect(sent('~~~\n@worker-3\n~~~')).toBe('~~~\n@worker-3\n~~~')
  })

  it("by the renderer's own parse (GFM's extensions too): a footnote's text is prose; a link written with an entity is a link", () => {
    expect(sent('a[^1]\n\n[^1]: ask @worker-3 here')).toBe(`a[^1]\n\n[^1]: ask <@agent:${W}> here`)
    // Without GFM this one is a link reference definition, with no text at all.
    expect(sent('a[^1]\n\n[^1]: @worker-3')).toBe(`a[^1]\n\n[^1]: <@agent:${W}>`)
    expect(sent('see https&#58;//x.org/@worker-3 now')).toBe('see https&#58;//x.org/@worker-3 now')
  })

  it("a word that is an agent's name stays a word", () => {
    const words = [
      { id: 'A1', name: 'the' },
      { id: 'A2', name: 'ok' },
    ]
    const text = 'ok, fix the bug in the list'
    expect(outgoing(text, proseSpans(text), resolved, words)).toBe(text)
  })
})

describe("a post's limits (14.2)", () => {
  const file = (name: string, size: number) => ({ name, size }) as File
  it('a post always has a text: files alone are refused', () => {
    expect(problem('  \n', [file('a.png', 1)])).toEqual({ kind: 'noText' })
    expect(problem('\u200d\u200b', [])).toEqual({ kind: 'noText' })
    expect(problem('x', [])).toBeNull()
  })
  it('at most 20 files, 255 bytes a name, 32 MiB a post', () => {
    expect(problem('x', Array.from({ length: 21 }, (_, k) => file(`${k}`, 1)))).toEqual({ kind: 'tooMany', most: 20 })
    expect(problem('x', Array.from({ length: 20 }, (_, k) => file(`${k}`, 1)))).toBeNull()
    // 86 three-byte characters are 258 bytes.
    expect(problem('x', [file('文'.repeat(86), 1)])).toMatchObject({ kind: 'longName' })
    expect(problem('x', [file('文'.repeat(85), 1)])).toBeNull()
    expect(problem('x', [file('big', 32 * 1024 * 1024)])).toEqual({ kind: 'tooLarge', most: 32 * 1024 * 1024 })
    expect(problem('x', [file('big', 32 * 1024 * 1024 - 1)])).toBeNull()
  })
})

describe('a message sent since (Channel: to the newest)', () => {
  const pending = (...drafts: string[]) => drafts.map(draft => ({ draft }) as Pending)
  it('says a draft that was not pending before, and keeps no more than those pending now', () => {
    const first = sentSince(new Set(['a', 'b']), pending('b', 'c'))
    expect(first.fresh).toBe(true)
    expect([...first.now], 'a written and gone is not kept').toEqual(['b', 'c'])
    const next = sentSince(first.now, pending('c'))
    expect(next.fresh).toBe(false)
    expect([...next.now]).toEqual(['c'])
  })
})

describe('the outbox', () => {
  const post = (draft: string): Post => ({ to: { channel: 'intent', id: 'i' }, text: draft, draft, files: [] })
  const row = (draft: string) => ({ id: pendingId(draft), draft }) as Message
  const item = (draft: string, make = async () => post(draft)) => ({ draft, message: row(draft), post: make })
  const settle = () => new Promise(r => setTimeout(r, 0))

  it('draws each post at once and posts them in the order sent, each once the one before is answered', async () => {
    const answers: ((v: unknown) => void)[] = []
    const send = vi.fn((_: Post) => new Promise(r => answers.push(r)))
    const o = new Outbox(send)
    const b = item('b')
    const made = vi.spyOn(b, 'post')
    o.add(item('a'))
    o.add(b)
    await settle()
    // The second is drawn at once, and neither made nor posted while the first is unanswered.
    expect(send.mock.calls.map(c => (c[0] as Post).draft)).toEqual(['a'])
    expect(made).not.toHaveBeenCalled()
    expect(o.snapshot().map(p => [p.draft, p.state])).toEqual([
      ['a', 'sending'],
      ['b', 'sending'],
    ])
    answers[0]!({})
    await settle()
    expect(send.mock.calls.map(c => (c[0] as Post).draft)).toEqual(['a', 'b'])
    expect(o.snapshot().map(p => p.state)).toEqual(['sent', 'sending'])
    answers[1]!({})
    await settle()
    expect(o.snapshot().map(p => p.state)).toEqual(['sent', 'sent'])
  })

  it('a post held or refused keeps its state, and the ones after it are posted in order', async () => {
    const send = vi.fn().mockRejectedValueOnce(new Unreachable()).mockRejectedValueOnce(new Error('refused')).mockResolvedValue({})
    const o = new Outbox(send)
    o.add(item('a'))
    o.add(item('b'))
    o.add(item('c'))
    await settle()
    expect(send.mock.calls.map(c => (c[0] as Post).draft)).toEqual(['a', 'b', 'c'])
    expect(o.snapshot().map(p => [p.draft, p.state])).toEqual([
      ['a', 'held'],
      ['b', 'refused'],
      ['c', 'sent'],
    ])
  })

  it('posts again in the order asked, after what is being posted; one removed before its turn is never posted', async () => {
    const answers: { ok: (v: unknown) => void; no: (e: unknown) => void }[] = []
    const send = vi.fn((_: Post) => new Promise((ok, no) => answers.push({ ok, no })))
    const o = new Outbox(send)
    o.add(item('a'))
    o.add(item('b'))
    o.add(item('c'))
    await settle()
    answers[0]!.no(new Unreachable())
    await settle()
    // b is being posted; a, held, is sent again after it, and c, removed, never.
    o.release()
    o.remove('c')
    await settle()
    expect(send.mock.calls.map(c => (c[0] as Post).draft)).toEqual(['a', 'b'])
    answers[1]!.ok({})
    await settle()
    expect(send.mock.calls.map(c => (c[0] as Post).draft)).toEqual(['a', 'b', 'a'])
    answers[2]!.ok({})
    await settle()
    expect(o.snapshot().map(p => [p.draft, p.state])).toEqual([
      ['a', 'sent'],
      ['b', 'sent'],
    ])
  })

  it('holds a post the service did not answer, and sends it again under the same draft id when the stream is back', async () => {
    const send = vi.fn().mockRejectedValueOnce(new Unreachable()).mockResolvedValue({})
    const o = new Outbox(send)
    o.add(item('a'))
    await settle()
    expect(o.snapshot()[0]!.state).toBe('held')
    o.release()
    await settle()
    expect(send.mock.calls.map(c => (c[0] as Post).draft)).toEqual(['a', 'a'])
    expect(o.snapshot()[0]!.state).toBe('sent')
  })

  it('keeps a refused post with its refusal until sent again or removed', async () => {
    const no = new Error('refused')
    const send = vi.fn().mockRejectedValueOnce(no).mockResolvedValue({})
    const o = new Outbox(send)
    o.add(item('a'))
    await settle()
    expect(o.snapshot()[0]).toMatchObject({ state: 'refused', error: no })
    o.release()
    expect(send).toHaveBeenCalledTimes(1)
    o.again('a')
    await settle()
    expect(o.snapshot()[0]!.state).toBe('sent')
    o.remove('a')
    expect(o.snapshot()).toEqual([])
  })

  it('makes the post when it sends it (its names resolved then); a failure to make it is held or refused as a post is', async () => {
    const send = vi.fn().mockResolvedValue({})
    const o = new Outbox(send)
    const make = vi.fn().mockRejectedValueOnce(new Unreachable()).mockRejectedValueOnce(new Error('no names')).mockResolvedValue(post('a'))
    o.add(item('a', make))
    await settle()
    expect(o.snapshot()[0]!.state).toBe('held')
    o.again('a')
    await settle()
    expect(o.snapshot()[0]).toMatchObject({ state: 'refused' })
    o.again('a')
    await settle()
    expect(make).toHaveBeenCalledTimes(3)
    expect(send.mock.calls.map(c => (c[0] as Post).draft)).toEqual(['a'])
    expect(o.snapshot()[0]!.state).toBe('sent')
  })

  it('a sent post keeps only what its row shows: how it was made (its text, its files) is let go at the success', async () => {
    const o = new Outbox(async () => ({}))
    const a = item('a')
    o.add(a)
    await settle()
    expect(o.snapshot()).toStrictEqual([{ draft: 'a', message: a.message, state: 'sent' }])
    o.again('a')
    await settle()
    expect(o.snapshot()).toStrictEqual([{ draft: 'a', message: a.message, state: 'sent' }])
  })

  it('lets go of a post once the list shows it written, by its draft id', () => {
    const o = new Outbox(() => new Promise(() => {}))
    o.add(item('a'))
    o.add(item('b'))
    o.written([{ id: 'm9', draft: 'a' } as Message])
    expect(o.snapshot().map(p => p.draft)).toEqual(['b'])
  })

  it('one queue for the page: a post in a thread of a channel, and one in another conversation to another recipient, wait until the post before is settled', async () => {
    const answers: { ok: (v: unknown) => void; no: (e: unknown) => void }[] = []
    const send = vi.fn((_: Post) => new Promise((ok, no) => answers.push({ ok, no })))
    const all = new Outboxes(send)
    const channel = all.of({ project: 'p', intent: 'i' })
    const thread = all.of({ project: 'p', intent: 'i', root: 'r' })
    const other = all.of({ project: 'p' })
    // To the same recipient, in the channel and then in a thread of it.
    channel.add(item('a'))
    thread.add(item('c'))
    // To another recipient, in another conversation.
    other.add(item('b'))
    await settle()
    expect(send.mock.calls.map(c => c[0].draft)).toEqual(['a'])
    // Each drawn at once in its own conversation.
    expect([channel, thread, other].map(o => o.snapshot().map(p => [p.draft, p.state]))).toEqual([[['a', 'sending']], [['c', 'sending']], [['b', 'sending']]])
    answers[0]!.no(new Unreachable())
    await settle()
    expect(send.mock.calls.map(c => c[0].draft)).toEqual(['a', 'c'])
    answers[1]!.ok({})
    await settle()
    expect(send.mock.calls.map(c => c[0].draft)).toEqual(['a', 'c', 'b'])
    // Sent again through the same queue: after what is being posted.
    all.release()
    await settle()
    expect(send.mock.calls.map(c => c[0].draft)).toEqual(['a', 'c', 'b'])
    answers[2]!.ok({})
    await settle()
    expect(send.mock.calls.map(c => c[0].draft)).toEqual(['a', 'c', 'b', 'a'])
    answers[3]!.ok({})
    await settle()
    expect([channel, thread, other].map(o => o.snapshot().map(p => p.state))).toEqual([['sent'], ['sent'], ['sent']])
  })

  it('a post is settled when the list shows it written, before its answer: the next goes, and the late answer changes nothing', async () => {
    const answers: ((v: unknown) => void)[] = []
    const send = vi.fn((_: Post) => new Promise(r => answers.push(r)))
    const o = new Outbox(send)
    o.add(item('a'))
    o.add(item('b'))
    await settle()
    expect(send.mock.calls.map(c => c[0].draft)).toEqual(['a'])
    o.written([{ id: 'm9', draft: 'a' } as Message])
    await settle()
    expect(send.mock.calls.map(c => c[0].draft)).toEqual(['a', 'b'])
    const shown = o.snapshot()
    answers[0]!({})
    await settle()
    expect(send.mock.calls.map(c => c[0].draft)).toEqual(['a', 'b'])
    expect(o.snapshot()).toBe(shown)
    answers[1]!({})
    await settle()
    expect(o.snapshot().map(p => [p.draft, p.state])).toEqual([['b', 'sent']])
  })

  describe("an answer in a question's card, which another window may give too", () => {
    const answer = { ...item('card'), byReceipt: vi.fn() }
    const theirs = { id: 'theirs', draft: 'card' } as Message
    const mine = { id: 'mine', draft: 'card' } as Message

    it('on its way, another answer under the same draft does not end it, nor its turn; written, it goes by the message its own receipt names', async () => {
      const answers: ((v: unknown) => void)[] = []
      const send = vi.fn((_: Post) => new Promise(r => answers.push(r)))
      const o = new Outbox(send)
      o.add(answer)
      o.add(item('b'))
      o.written([theirs])
      await settle()
      expect(send.mock.calls.map(c => c[0].draft)).toEqual(['card'])
      expect(o.snapshot().map(p => [p.draft, p.state])).toEqual([['card', 'sending'], ['b', 'sending']])
      answers[0]!('mine')
      await settle()
      expect(send.mock.calls.map(c => c[0].draft)).toEqual(['card', 'b'])
      o.written([theirs])
      expect(o.snapshot().map(p => [p.draft, p.state])).toEqual([['card', 'sent'], ['b', 'sending']])
      o.written([mine])
      expect(o.snapshot().map(p => p.draft)).toEqual(['b'])
    })

    it('refused, it stays with its refusal, the list read anew before it and after', async () => {
      let no!: (e: unknown) => void
      const o = new Outbox(() => new Promise((_, r) => (no = r)))
      o.add(answer)
      await settle()
      o.written([theirs])
      no(new Error('answered'))
      await settle()
      o.written([theirs])
      expect(o.snapshot()).toMatchObject([{ draft: 'card', state: 'refused', message: answer.message }])
    })

    it('its reply lost, it is sent again though the list shows it, and goes by the receipt that then comes', async () => {
      const send = vi.fn().mockRejectedValueOnce(new Unreachable()).mockResolvedValue('mine')
      const o = new Outbox(send)
      o.add(answer)
      await settle()
      o.written([mine])
      expect(o.snapshot().map(p => p.state)).toEqual(['held'])
      o.release()
      await settle()
      expect(send).toHaveBeenCalledTimes(2)
      expect(answer.byReceipt.mock.lastCall).toEqual(['mine'])
      o.written([mine])
      expect(o.snapshot()).toEqual([])
    })
  })

  it("asks for the browser's leave warning only while a post is held or sending; nothing is stored, nothing runs otherwise", async () => {
    const leaving = () => {
      const e = new Event('beforeunload', { cancelable: true })
      window.dispatchEvent(e)
      return e.defaultPrevented
    }
    const added = vi.spyOn(window, 'addEventListener')
    const removed = vi.spyOn(window, 'removeEventListener')
    const answers: { ok: (v: unknown) => void; no: (e: unknown) => void }[] = []
    const all = new Outboxes(() => new Promise((ok, no) => answers.push({ ok, no })))
    const o = all.of({ project: 'p', intent: 'i' })
    const beforeunload = (s: typeof added) => s.mock.calls.filter(c => c[0] === 'beforeunload').length
    expect(beforeunload(added)).toBe(0)
    expect(leaving()).toBe(false)
    o.add(item('a'))
    o.add(item('b'))
    await settle()
    expect(leaving()).toBe(true)
    answers[0]!.no(new Unreachable())
    await settle()
    answers[1]!.ok({})
    await settle()
    // One held, none sending: still asked.
    expect(leaving()).toBe(true)
    all.release()
    await settle()
    answers[2]!.ok({})
    await settle()
    expect(leaving()).toBe(false)
    expect([beforeunload(added), beforeunload(removed)]).toEqual([1, 1])
    expect(localStorage.length).toBe(0)
    vi.restoreAllMocks()
  })
})

describe('a text that has to say something', () => {
  it.each([
    [undefined, ''], [' \n', ''], ['\u200d', ''], ['\u200c \u200b', ''], ['\u0000\u001b', ''],
    [' x ', 'x'], ['a\u200b b', 'a b'], ['\u{1f469}\u200d\u{1f680}', '\u{1f469}\u200d\u{1f680}'],
  ])('%j is sent as %j', (text, sent) => expect(written(text)).toBe(sent))
})
