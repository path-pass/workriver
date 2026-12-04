import { describe, expect, it } from 'vitest'
import { Refused } from '../api/client'
import type { Way } from '../api/calls'
import { ALWAYS, Stopped, type Life } from '../api/live'
import type { ChatPage, Message } from '../api/types'
import type { Held } from './list'
import { Reads } from './reads'

function m(id: string, pos: number | null = null): Message {
  return {
    id,
    project: 'p',
    place: { channel: { kind: 'intent', id: 'i' }, root: null },
    author: { kind: 'system' },
    kind: 'text',
    text: id,
    long: false,
    record: null,
    recipient: null,
    created_at: '2026-12-05T00:00:00Z',
    pos,
  }
}
const page = (ids: string[], p: Partial<ChatPage> = {}): ChatPage => ({ messages: ids.map((id, k) => m(id, k + 1)), hub: { n: 1, machine: 'm' }, upto: 'u0', ...p })
const refused = (code: string) => new Refused(422, { kind: 'invalid', code, params: {}, message: code })

/** A service the test answers by hand, request by request. */
function service() {
  const asked: Way[] = []
  const waiting: { resolve: (p: ChatPage) => void; reject: (e: unknown) => void }[] = []
  return {
    asked,
    read: (way: Way) => {
      asked.push(way)
      return new Promise<ChatPage>((resolve, reject) => waiting.push({ resolve, reject }))
    },
    /** Answers the `k`th request waiting (the oldest by default), then lets the reader go on. */
    async answer(p: ChatPage | Error, k = 0) {
      const w = waiting.splice(k, 1)[0]!
      if (p instanceof Error) w.reject(p)
      else w.resolve(p)
      await new Promise(r => setTimeout(r, 0))
    },
    /** Settles the `k`th request waiting without letting the reader go on (two answers that settle together). */
    settle(p: ChatPage | Error, k = 0) {
      const w = waiting.splice(k, 1)[0]!
      if (p instanceof Error) w.reject(p)
      else w.resolve(p)
    },
    get waiting() {
      return waiting.length
    },
  }
}

function reads(s: ReturnType<typeof service>, at?: string) {
  const seen: { held?: Held; error?: unknown }[] = []
  let reloads = 0
  // The reader's read once more, as the hub's reader does after the one in flight.
  const r: Reads = new Reads({ read: s.read, reload: () => reloads++, again: () => void r.read(ALWAYS) }, at, (held, error) => seen.push({ held, error }))
  return { r, seen, last: () => seen[seen.length - 1]!, reloads: () => reloads }
}
const ids = (h?: Held) => h?.items.map(x => x.id)

describe("a read's answer (page.md 21.2 rule 4)", () => {
  it('catching up goes on from the position each page gave for it (newer), not from its upto', async () => {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(page(['a'], { upto: 'u1' }))
    void c.r.read(ALWAYS)
    await s.answer(page(['b'], { newer: 'n2', upto: 'x2' }))
    await s.answer(page(['c'], { upto: 'u3' }))
    expect(s.asked.slice(1)).toEqual([{ after: 'u1' }, { after: 'n2' }])
  })

  it('going on from a list that does not reach the newest reads from its newer', async () => {
    const s = service()
    const c = reads(s, 'x')
    void c.r.read(ALWAYS)
    await s.answer(page(['x'], { newer: 'n1', upto: 'x1' }))
    void c.r.onward('x')
    expect(s.asked[1]).toEqual({ after: 'n1' })
  })

  it('a notice heard while the list goes on is read once a page reaches the newest', async () => {
    const s = service()
    const c = reads(s, 'x')
    void c.r.read(ALWAYS)
    await s.answer(page(['x'], { newer: 'n1', upto: 'n1' }))
    void c.r.onward('x')
    // A notice while that page is on its way: nothing to read yet, but it is not forgotten.
    await c.r.read(ALWAYS)
    expect(s.asked).toHaveLength(2)
    await s.answer(page(['y'], { upto: 'u2' }))
    expect(s.asked[2]).toEqual({ after: 'u2' })
  })

  it('a failure for a list no longer shown changes nothing', async () => {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(page(['c'], { older: 'o1', upto: 'u1' }))
    void c.r.older('c')
    void c.r.read(ALWAYS)
    await s.answer(refused('position.invalid'), 1)
    await s.answer(page(['z'], { upto: 'u9' }), 1)
    // The older page of the list read before fails last.
    await s.answer(refused('http.500'))
    expect(ids(c.last().held)).toEqual(['z'])
    expect(c.last().error).toBeUndefined()
  })

  it('another page machine reloads once, and only for the list still shown', async () => {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(page(['c'], { older: 'o1', upto: 'u1' }))
    void c.r.older('c')
    void c.r.read(ALWAYS)
    await s.answer(refused('chat.other_page_machine'))
    await s.answer(refused('chat.other_page_machine'))
    expect(c.reloads()).toBe(1)
    // A list closed (the view went to another channel) asks for nothing.
    const t = service()
    const d = reads(t)
    void d.r.read(ALWAYS)
    d.r.close()
    await t.answer(refused('chat.other_page_machine'))
    expect(d.reloads()).toBe(0)
    expect(d.seen).toEqual([])
  })
})

describe("a list's generation owns everything the list holds", () => {
  it('a page and a failure that settle together: the failure ends the list, the page is not used', async () => {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(page(['c'], { older: 'o1', upto: 'u1' }))
    const up = c.r.older('c')
    void c.r.read(ALWAYS)
    // The older page and the catch-up's failure settle in the same turn.
    s.settle(page(['b']), 0)
    s.settle(refused('http.500'), 0)
    await expect(up).resolves.toBeUndefined()
    expect(c.last().error).toBeInstanceOf(Refused)
  })

  it('a new list starts with nothing on its way: an old list’s page up does not hold up the new one’s', async () => {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(page(['c'], { older: 'o1', upto: 'u1' }))
    void c.r.older('c')
    void c.r.read(ALWAYS)
    // The catch-up's position is refused: the list is read from the newest again.
    await s.answer(refused('position.invalid'), 1)
    await s.answer(page(['z'], { older: 'o9', upto: 'u9' }), 1)
    // The old page up has not come back; the new list's top asks for its own.
    void c.r.older('z')
    expect(s.asked[s.asked.length - 1]).toEqual({ before: 'o9' })
    // The old one comes back: it clears nothing of the new list's, whose page up is still on its way.
    await s.answer(page(['b']), 0)
    void c.r.older('z')
    expect(s.asked.filter(w => w.before === 'o9')).toHaveLength(1)
  })

  it('a list ended by another page machine asks nothing more: the reload is asked once', async () => {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(page(['a'], { upto: 'u1' }))
    void c.r.read(ALWAYS)
    await s.answer(refused('chat.other_page_machine'))
    // The page has not gone yet; a notice comes.
    void c.r.read(ALWAYS)
    expect(s.waiting).toBe(0)
    expect(c.reloads()).toBe(1)
  })
})

describe("a conversation's reads (page.md 21.2 rule 4)", () => {
  it('opens back from the newest', async () => {
    const s = service()
    const c = reads(s)
    const done = c.r.read(ALWAYS)
    expect(s.asked).toEqual([{}])
    await s.answer(page(['a', 'b'], { older: 'o1', upto: 'u1' }))
    await done
    expect(ids(c.last().held)).toEqual(['a', 'b'])
  })

  it('opens around the message it jumps to', async () => {
    const s = service()
    const c = reads(s, 'x')
    const done = c.r.read(ALWAYS)
    expect(s.asked).toEqual([{ around: 'x' }])
    await s.answer(page(['w', 'x', 'y'], { older: 'o1', newer: 'n1', upto: 'n1' }))
    await done
    expect(c.last().held?.end).toBe(false)
  })

  it('catches up from the upto held, page after page, until a page has no newer', async () => {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(page(['a'], { upto: 'u1' }))
    const done = c.r.read(ALWAYS)
    await s.answer(page(['b'], { newer: 'n2', upto: 'n2' }))
    await s.answer(page(['c'], { newer: 'n3', upto: 'n3' }))
    await s.answer(page(['d'], { upto: 'u4' }))
    await done
    expect(s.asked.slice(1)).toEqual([{ after: 'u1' }, { after: 'n2' }, { after: 'n3' }])
    expect(ids(c.last().held)).toEqual(['a', 'b', 'c', 'd'])
    expect(c.last().held).toMatchObject({ upto: 'u4', end: true })
  })

  it('stops between two pages when its view hid, and goes on from the upto it holds', async () => {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(page(['a'], { upto: 'u1' }))
    const life: { ended: boolean } = { ended: false }
    const done = c.r.read(life as Life).then(() => 'went on', (e: unknown) => e)
    life.ended = true
    await s.answer(page(['b'], { newer: 'n2', upto: 'n2' }))
    expect(await done).toBeInstanceOf(Stopped)
    expect(s.waiting).toBe(0)
    life.ended = false
    void c.r.read(life as Life)
    expect(s.asked[s.asked.length - 1]).toEqual({ after: 'n2' })
  })

  it('a list that does not reach the newest reads nothing on a notice, and goes on one page at its bottom', async () => {
    const s = service()
    const c = reads(s, 'x')
    void c.r.read(ALWAYS)
    await s.answer(page(['x'], { newer: 'n1', upto: 'n1' }))
    await c.r.read(ALWAYS)
    expect(s.asked).toHaveLength(1)
    void c.r.onward('x')
    void c.r.onward('x')
    expect(s.asked.slice(1)).toEqual([{ after: 'n1' }])
    await s.answer(page(['y'], { newer: 'n2', upto: 'n2' }))
    expect(ids(c.last().held)).toEqual(['x', 'y'])
    expect(s.waiting).toBe(0)
  })

  it('pages up from older, one request at a time, and not past the oldest', async () => {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(page(['c'], { older: 'o1', upto: 'u1' }))
    void c.r.older('c')
    void c.r.older('c')
    expect(s.asked.slice(1)).toEqual([{ before: 'o1' }])
    await s.answer(page(['b']))
    expect(ids(c.last().held)).toEqual(['b', 'c'])
    void c.r.older('b')
    expect(s.asked).toHaveLength(2)
  })

  it('an ask made of a list drawn before the last page came reads nothing', async () => {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(page(['c'], { older: 'o1', upto: 'u1' }))
    void c.r.older('c')
    await s.answer(page(['b'], { older: 'o0' }))
    // The list drawn still starts at c: its top was reached before b came.
    void c.r.older('c')
    expect(s.asked).toHaveLength(2)
    void c.r.older('b')
    expect(s.asked[2]).toEqual({ before: 'o0' })
  })

  it('an invalid position reads from the newest again', async () => {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(page(['a'], { upto: 'u1' }))
    void c.r.read(ALWAYS)
    await s.answer(refused('position.invalid'))
    expect(s.asked[2]).toEqual({})
    // What was shown stays until then: no frame for it.
    expect(c.seen.every(x => x.error === undefined)).toBe(true)
    await s.answer(page(['z'], { upto: 'u9' }))
    expect(ids(c.last().held)).toEqual(['z'])
  })

  it('an older page read before the list was read again is not put into the new one', async () => {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(page(['c'], { older: 'o1', upto: 'u1' }))
    void c.r.older('c')
    void c.r.read(ALWAYS)
    // The catch-up's position is refused: the list is read from the newest again.
    await s.answer(refused('position.invalid'), 1)
    await s.answer(page(['z'], { upto: 'u9' }), 1)
    expect(ids(c.last().held)).toEqual(['z'])
    // The older page comes last: it was of the list read before.
    await s.answer(page(['b']))
    expect(ids(c.last().held)).not.toContain('b')
  })

  it('another page machine reloads the page', async () => {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(refused('chat.other_page_machine'))
    expect(c.reloads()).toBe(1)
  })

  it('a failed first read is shown; the next read starts again', async () => {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(refused('http.500'))
    expect(c.last().error).toBeInstanceOf(Refused)
    void c.r.read(ALWAYS)
    expect(s.asked[1]).toEqual({})
  })
})
