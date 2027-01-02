import { describe, expect, it, vi } from 'vitest'
import { Refused, Unreachable } from '../api/client'
import type { Way } from '../api/calls'
import { ALWAYS, Live, READ_EVERY_MS, Stopped, type Life } from '../api/live'
import type { ChatPage, Message } from '../api/messages'
import type { Kind, Notice } from '../api/stream'
import { forward, type Held } from './list'
import { Reads } from './reads'

function m(id: string, pos: number): Message {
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
    replies: null,
    replies_shown: null,
    draft: null,
    attachments: [],
  }
}
const page = (ids: string[], p: Partial<ChatPage> = {}): ChatPage => ({ messages: ids.map((id, k) => m(id, k + 1)), upto: 'u0', ...p })
const refused = (code: string, status = 422) => new Refused(status, { kind: 'invalid', code, params: {}, message: code })

/** A service the test answers by hand, request by request: pages, and messages by id. */
function service() {
  const asked: Way[] = []
  const byIds: string[][] = []
  // eslint-disable-next-line @typescript-eslint/no-explicit-any -- a page or messages, as asked
  const waiting: { resolve: (p: any) => void; reject: (e: unknown) => void }[] = []
  return {
    asked,
    byIds,
    read: (way: Way) => {
      asked.push(way)
      return new Promise<ChatPage>((resolve, reject) => waiting.push({ resolve, reject }))
    },
    byId: (ids: string[]) => {
      byIds.push(ids)
      return new Promise<Message[]>((resolve, reject) => waiting.push({ resolve, reject }))
    },
    /** Answers the `k`th request waiting (the oldest by default), then lets the reader go on. */
    async answer(p: ChatPage | Message[] | Error, k = 0) {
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
  const seen: { held?: Held; error?: unknown; heard?: boolean }[] = []
  // The reader's read once more, as `Live`'s reader does after the one in flight.
  const unread: unknown[] = []
  const r: Reads = new Reads({ read: s.read, byId: s.byId, again: () => void r.read(ALWAYS), failed: e => void unread.push(e) }, at, (held, error, _made, heard) => seen.push({ held, error, heard }))
  return { r, seen, unread, last: () => seen[seen.length - 1]! }
}
const ids = (h?: Held) => h?.items.map(x => x.id)
const of = (...kinds: Kind[]): Notice => ({ kinds })

describe("a read's answer (page.md 21.2 rule 4)", () => {
  it('a first page arriving after a newer jump is never shown', async () => {
    const s = service()
    const old = reads(s, 'a')
    const first = old.r.read(ALWAYS)
    old.r.close()
    const current = reads(s, 'b')
    const next = current.r.read(ALWAYS)
    s.settle(page(['b']), 1)
    await next
    s.settle(page(['a']))
    await first
    expect(old.seen).toEqual([])
    expect(current.seen.map(row => ids(row.held))).toEqual([['b']])
  })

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
    void c.r.onward(c.last().held!)
    expect(s.asked[1]).toEqual({ after: 'n1' })
  })

  it('a notice heard while the list goes on is read once a page reaches the newest', async () => {
    const s = service()
    const c = reads(s, 'x')
    void c.r.read(ALWAYS)
    await s.answer(page(['x'], { newer: 'n1', upto: 'n1' }))
    void c.r.onward(c.last().held!)
    // A notice while that page is on its way: no page to read yet, but it is not forgotten
    // (and the row drawn is read again).
    void c.r.read(ALWAYS)
    await new Promise(r => setTimeout(r, 0))
    expect(s.asked).toHaveLength(2)
    expect(s.byIds).toEqual([['x']])
    await s.answer(page(['y'], { upto: 'u2' }))
    expect(s.asked[2]).toEqual({ after: 'u2' })
  })

  it('a failure for a list no longer shown changes nothing', async () => {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(page(['c'], { older: 'o1', upto: 'u1' }))
    void c.r.older(c.last().held!)
    void c.r.read(ALWAYS)
    await s.answer(refused('position.invalid'), 1)
    await s.answer(page(['z'], { upto: 'u9' }), 1)
    // The older page of the list read before fails last.
    await s.answer(refused('http.500'))
    expect(ids(c.last().held)).toEqual(['z'])
    expect(c.last().error).toBeUndefined()
  })
})

describe('to the newest (page.md 7.1)', () => {
  it('a list that does not reach the newest says when a notice was heard, and is read anew from the newest', async () => {
    const s = service()
    const c = reads(s, 'x')
    void c.r.read(ALWAYS)
    await s.answer(page(['x'], { older: 'o1', newer: 'n1', upto: 'n1' }))
    expect(c.last().heard).toBe(false)
    void c.r.onward(c.last().held!)
    // A read (any notice, the stream's first event): nothing to read for it yet, nothing marked.
    void c.r.read(ALWAYS)
    await s.answer([m('x', 1)], 1)
    expect(c.last().heard).toBe(false)
    // Another kind may change how a card stands, and is no new message; nor does a stream that is back name one.
    for (const other of [of('inputs', 'work'), undefined]) c.r.heard(other)
    expect(c.last().heard).toBe(false)
    // A notice of chat: the list says it was heard.
    c.r.heard(of('inputs', 'chat'))
    expect(c.last().heard).toBe(true)
    c.r.newest()
    // Read from the newest: a new list; the page on of the old one is not used when it comes.
    expect(s.asked[s.asked.length - 1]).toEqual({})
    await s.answer(page(['y']), 0)
    await s.answer(page(['z'], { older: 'o9', upto: 'u9' }))
    expect(ids(c.last().held)).toEqual(['z'])
    expect(c.last().held!.end).toBe(true)
    expect(c.last().heard).toBe(false)
  })

  it('a notice heard is forgotten once the list reaches the newest of itself: away again, it is not said', async () => {
    const s = service()
    const c = reads(s, 'x')
    void c.r.read(ALWAYS)
    await s.answer(page(['x'], { older: 'o1', newer: 'n1', upto: 'n1' }))
    c.r.heard(of('chat'))
    expect(c.last().heard).toBe(true)
    // Read on to the newest: the list reaches it, the notice is read.
    void c.r.onward(c.last().held!)
    await s.answer(page(['y'], { upto: 'u2' }))
    expect(c.last().held!.end).toBe(true)
    expect(c.last().heard).toBe(false)
    // The view meets its last row, then the reader goes up and its last page is dropped: away again, with no notice since.
    c.r.drawn(['y'], 'y')
    c.r.drawn(['x'])
    c.r.keep(c.last().held!, 0, 0)
    expect(c.last().held!.end).toBe(false)
    expect(c.last().heard).toBe(false)
  })

  it.each([
    ['came while the reader was up: it is said', false],
    ['was seen before the reader went up: it is not said', true],
  ])('a newest message dropped with its page that %s', async (_, met) => {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(page(['x'], { upto: 'u1' }))
    c.r.drawn(['x'], 'x')
    c.r.drawn(['x'])
    // Its notice says nothing: the list reaches the newest and reads it.
    c.r.heard(of('chat'))
    void c.r.read(ALWAYS)
    await s.answer(page(['y'], { upto: 'u2' }))
    expect(ids(c.last().held)).toEqual(['x', 'y'])
    if (met) c.r.drawn(['y'], 'y')
    c.r.drawn(['x'])
    c.r.keep(c.last().held!, 0, 0)
    expect(c.last().held!.end).toBe(false)
    expect(c.last().heard).toBe(!met)
  })

  it('asked again before the newest has come, it reads it once', async () => {
    const s = service()
    const c = reads(s, 'x')
    void c.r.read(ALWAYS)
    await s.answer(page(['x'], { newer: 'n1', upto: 'n1' }))
    c.r.newest()
    c.r.newest()
    expect(s.asked.filter(w => Object.keys(w).length === 0)).toHaveLength(1)
  })
})

describe('a list read anew without an answer (page.md 11)', () => {
  it.each(['to the newest', 'a position refused'])('%s: what is shown stays, and the next read shows the new list', async way => {
    const s = service()
    let owed: Promise<void> = Promise.resolve()
    const seen: { held?: Held; error?: unknown }[] = []
    const r: Reads = new Reads({ read: s.read, byId: s.byId, again: () => void (owed = r.read(ALWAYS)), failed: () => {} }, undefined, (held, error) => seen.push({ held, error }))
    void r.read(ALWAYS)
    await s.answer(page(['a'], { older: 'o1', upto: 'u1' }))
    void r.older(seen.at(-1)!.held!)
    if (way === 'to the newest') r.newest()
    else {
      void r.read(ALWAYS)
      await s.answer(refused('position.invalid'), 1)
    }
    const cut = expect(owed).rejects.toBeInstanceOf(Unreachable)
    await s.answer(new Unreachable(), 1)
    await cut
    expect(ids(seen.at(-1)!.held)).toEqual(['a'])
    // The old list's page up is not used, though that list still stands.
    await s.answer(page(['old']))
    expect(ids(seen.at(-1)!.held)).toEqual(['a'])
    void r.read(ALWAYS)
    expect(s.asked.at(-1)).toEqual({})
    await s.answer(page(['z'], { upto: 'u9' }))
    expect(ids(seen.at(-1)!.held)).toEqual(['z'])
    expect(seen.every(x => x.error === undefined)).toBe(true)
  })
})

describe('a page is asked for the list drawn', () => {
  it('a list drawn before, with the same first and last rows, asks for nothing', async () => {
    const s = service()
    const c = reads(s, 'x')
    void c.r.read(ALWAYS)
    await s.answer(page(['x'], { older: 'o1', newer: 'n1', upto: 'n1' }))
    const drawn = c.last().held!
    // The row is read again by id, edited (a notice of it): the list held is another, its rows the same.
    void c.r.read(ALWAYS)
    await s.answer([{ ...m('x', 1), text: 'edited' }])
    expect(c.last().held).not.toBe(drawn)
    expect(ids(c.last().held)).toEqual(ids(drawn))
    const asked = s.asked.length
    void c.r.older(drawn)
    void c.r.onward(drawn)
    expect(s.asked.slice(asked)).toEqual([])
  })
})

describe("a list's generation owns everything the list holds", () => {
  it('a page and a failure that settle together: the failure ends the list, the page is not used', async () => {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(page(['c'], { older: 'o1', upto: 'u1' }))
    const up = c.r.older(c.last().held!)
    void c.r.read(ALWAYS)
    // The older page and the catch-up's failure settle in the same turn.
    s.settle(page(['b']), 0)
    s.settle(refused('http.404', 404), 0)
    await expect(up).resolves.toBeUndefined()
    expect(c.last().error).toBeInstanceOf(Refused)
  })

  it('a new list starts with nothing on its way: an old list’s page up does not hold up the new one’s', async () => {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(page(['c'], { older: 'o1', upto: 'u1' }))
    void c.r.older(c.last().held!)
    void c.r.read(ALWAYS)
    // The catch-up's position is refused: the list is read from the newest again.
    await s.answer(refused('position.invalid'), 1)
    await s.answer(page(['z'], { older: 'o9', upto: 'u9' }), 1)
    // The old page up has not come back; the new list's top asks for its own.
    void c.r.older(c.last().held!)
    expect(s.asked[s.asked.length - 1]).toEqual({ before: 'o9' })
    // The old one comes back: it clears nothing of the new list's, whose page up is still on its way.
    await s.answer(page(['b']), 0)
    void c.r.older(c.last().held!)
    expect(s.asked.filter(w => w.before === 'o9')).toHaveLength(1)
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
    // Then the rows drawn, read again by id.
    await s.answer([])
    await done
    expect(s.asked.slice(1)).toEqual([{ after: 'u1' }, { after: 'n2' }, { after: 'n3' }])
    expect(s.byIds).toEqual([['a']])
    expect(ids(c.last().held)).toEqual(['a', 'b', 'c', 'd'])
    expect([forward(c.last().held!), c.last().held!.end]).toEqual(['u4', true])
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

  it('a list that does not reach the newest reads no page on a notice (its rows drawn read again), and goes on one page at its bottom', async () => {
    const s = service()
    const c = reads(s, 'x')
    void c.r.read(ALWAYS)
    await s.answer(page(['x'], { newer: 'n1', upto: 'n1' }))
    const notice = c.r.read(ALWAYS)
    await s.answer([m('x', 1)])
    await notice
    expect(s.asked).toHaveLength(1)
    expect(s.byIds).toEqual([['x']])
    void c.r.onward(c.last().held!)
    void c.r.onward(c.last().held!)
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
    void c.r.older(c.last().held!)
    void c.r.older(c.last().held!)
    expect(s.asked.slice(1)).toEqual([{ before: 'o1' }])
    await s.answer(page(['b']))
    expect(ids(c.last().held)).toEqual(['b', 'c'])
    void c.r.older(c.last().held!)
    expect(s.asked).toHaveLength(2)
  })

  it('pages dropped are read again from the position their neighbour gave; a list kept short of the newest goes on from its bottom', async () => {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(page(['e'], { older: 'b5', upto: 'f5' }))
    void c.r.older(c.last().held!)
    await s.answer(page(['d'], { older: 'b4', newer: 'f4', upto: 'f4' }))
    void c.r.older(c.last().held!)
    await s.answer(page(['c'], { older: 'b3', newer: 'f3', upto: 'f3' }))
    expect(ids(c.last().held)).toEqual(['c', 'd', 'e'])
    // The bottom page dropped: the list no longer reaches the newest.
    c.r.keep(c.last().held!, 0, 1)
    expect(ids(c.last().held)).toEqual(['c', 'd'])
    expect(c.last().held!.end).toBe(false)
    // A notice is kept, not read; the bottom is read again from the position d gave.
    void c.r.read(ALWAYS)
    void c.r.onward(c.last().held!)
    expect(s.asked.at(-1)).toEqual({ after: 'f4' })
    await s.answer(page(['e'], { older: 'b5', upto: 'f5' }))
    expect(c.last().held!.end).toBe(true)
    // What was heard is read now: catching up from e's position.
    expect(s.asked.at(-1)).toEqual({ after: 'f5' })
    // The top page dropped: back from the position d gave.
    c.r.keep(c.last().held!, 1, 2)
    void c.r.older(c.last().held!)
    expect(s.asked.at(-1)).toEqual({ before: 'b4' })
  })

  it('a keep of a list drawn before the last page came drops nothing, the page above it or below', async () => {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(page(['b'], { older: 'o1', upto: 'u1' }))
    const drawn = c.last().held!
    void c.r.older(c.last().held!)
    await s.answer(page(['a']))
    const before = c.seen.length
    c.r.keep(drawn, 0, 0)
    expect(c.seen.length).toBe(before)
    // A page caught up below: the list drawn before it still starts at the same message.
    const above = c.last().held!
    void c.r.read(ALWAYS)
    await s.answer(page(['c'], { older: 'o2', upto: 'u2' }))
    c.r.keep(above, 0, 1)
    expect(ids(c.last().held)).toEqual(['a', 'b', 'c'])
    expect(c.last().held!.end).toBe(true)
  })

  it('an ask made of a list drawn before the last page came reads nothing', async () => {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(page(['c'], { older: 'o1', upto: 'u1' }))
    const drawn = c.last().held!
    void c.r.older(drawn)
    await s.answer(page(['b'], { older: 'o0' }))
    // The list drawn still starts at c: its top was reached before b came.
    void c.r.older(drawn)
    expect(s.asked).toHaveLength(2)
    void c.r.older(c.last().held!)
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
    void c.r.older(c.last().held!)
    void c.r.read(ALWAYS)
    // The catch-up's position is refused: the list is read from the newest again.
    await s.answer(refused('position.invalid'), 1)
    await s.answer(page(['z'], { upto: 'u9' }), 1)
    expect(ids(c.last().held)).toEqual(['z'])
    // The older page comes last: it was of the list read before.
    await s.answer(page(['b']))
    expect(ids(c.last().held)).not.toContain('b')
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

describe('an answer is for the edge it was asked from (page.md 7.1)', () => {
  /** A list of three pages, c d e, reaching the newest. */
  async function three() {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(page(['e'], { older: 'b5', upto: 'f5' }))
    void c.r.older(c.last().held!)
    await s.answer(page(['d'], { older: 'b4', newer: 'f4', upto: 'f4' }))
    void c.r.older(c.last().held!)
    await s.answer(page(['c'], { older: 'b3', newer: 'f3', upto: 'f3' }))
    return { s, c }
  }

  it('a page up that comes after its top was dropped is not put above the pages left', async () => {
    const { s, c } = await three()
    void c.r.older(c.last().held!)
    expect(s.asked.at(-1)).toEqual({ before: 'b3' })
    c.r.keep(c.last().held!, 1, 2)
    await s.answer(page(['a', 'b'], { older: 'b1', newer: 'f2', upto: 'f2' }))
    expect(ids(c.last().held)).toEqual(['d', 'e'])
    // Nothing is on its way up any more: the top is read from the position d gave.
    void c.r.older(c.last().held!)
    expect(s.asked.at(-1)).toEqual({ before: 'b4' })
  })

  it('a refusal of a page up whose top was dropped ends nothing', async () => {
    const { s, c } = await three()
    void c.r.older(c.last().held!)
    c.r.keep(c.last().held!, 1, 2)
    const asked = s.asked.length
    await s.answer(refused('position.invalid'))
    expect(c.last().error).toBeUndefined()
    expect(ids(c.last().held)).toEqual(['d', 'e'])
    expect(s.asked).toHaveLength(asked)
  })

  it('a page on that comes after its bottom was dropped is not put below the pages left', async () => {
    const s = service()
    const c = reads(s, 'a')
    void c.r.read(ALWAYS)
    await s.answer(page(['a'], { older: 'b1', newer: 'f1', upto: 'f1' }))
    void c.r.onward(c.last().held!)
    await s.answer(page(['b'], { older: 'b2', newer: 'f2', upto: 'f2' }))
    void c.r.onward(c.last().held!)
    expect(s.asked.at(-1)).toEqual({ after: 'f2' })
    c.r.keep(c.last().held!, 0, 0)
    await s.answer(page(['c'], { older: 'b3', newer: 'f3', upto: 'f3' }))
    expect(ids(c.last().held)).toEqual(['a'])
    void c.r.onward(c.last().held!)
    expect(s.asked.at(-1)).toEqual({ after: 'f1' })
  })

  it('catching up ends when its bottom was dropped, and what it was for is read once the list reaches the newest', async () => {
    const { s, c } = await three()
    void c.r.read(ALWAYS)
    expect(s.asked.at(-1)).toEqual({ after: 'f5' })
    c.r.keep(c.last().held!, 0, 1)
    const asked = s.asked.length
    await s.answer(page(['f'], { older: 'b6', newer: 'f6', upto: 'f6' }))
    expect(ids(c.last().held)).toEqual(['c', 'd'])
    expect(s.asked).toHaveLength(asked)
    // Back down: e read again from d's position, then what was heard.
    void c.r.onward(c.last().held!)
    await s.answer(page(['e'], { older: 'b5', upto: 'f5' }))
    expect(s.asked.at(-1)).toEqual({ after: 'f5' })
  })
})

describe('a notice of chat, deliveries or agents (page.md 21.2 rule 4)', () => {
  const said = (word: NonNullable<Message['delivery']>['word']) => ({ kind: 'message', agent: 'a', word, reason: null, beside: null, since: null, take_back: null }) as const

  it('a notice during the first read: the read after it reads the rows drawn again by id, in one request, each replaced whole', async () => {
    const s = service()
    const c = reads(s)
    const a = { ...m('a', 1), delivery: said('not_delivered') }
    void c.r.read(ALWAYS)
    // The notice comes now, with the first page on its way: its view reads once more after it.
    await s.answer({ messages: [a, m('b', 2)], upto: 'u1' })
    void c.r.read(ALWAYS)
    await s.answer(page([], { upto: 'u1' }))
    // Until the list says which rows it draws, the rows of the page it was given.
    expect(s.byIds).toEqual([['a', 'b']])
    await s.answer([{ ...a, delivery: said('in_progress') }, m('b', 2)])
    expect(c.last().held!.items.map(x => x.delivery?.word)).toEqual(['in_progress', undefined])
  })

  it("only the rows drawn, and a root's count of replies with them", async () => {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(page(['a', 'b', 'c'], { upto: 'u1' }))
    c.r.drawn(['b', 'c', 'draft:d1'])
    void c.r.read(ALWAYS)
    await s.answer(page([], { upto: 'u1' }))
    expect(s.byIds).toEqual([['b', 'c']])
    await s.answer([{ ...m('b', 2), replies: 3 }, m('c', 3)])
    expect(c.last().held!.items.map(x => x.replies)).toEqual([null, 3, null])
  })
})

describe('a page kept beside the view comes into it (page.md 7.1)', () => {
  const span = (from: number, to: number) => Array.from({ length: to - from + 1 }, (_, k) => m(`m${from + k}`, from + k))
  const names = (from: number, to: number) => span(from, to).map(x => x.id)
  /** A list of two pages, 1 to 50 and 51 to 100, and the reader on the first alone. */
  async function two() {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer({ messages: span(51, 100).map(x => ({ ...x, replies: 1, replies_unread: true })), older: 'o51', upto: 'u' })
    void c.r.older(c.last().held!)
    await s.answer({ messages: span(1, 50), upto: 'u51' })
    c.r.drawn(names(1, 50))
    expect(s.waiting, 'both pages are read as they came').toBe(0)
    /** A notice, and the read it brings, of the rows drawn. */
    const notice = async (n?: Notice) => {
      c.r.heard(n)
      void c.r.read(ALWAYS)
      await s.answer({ messages: [], upto: 'u' })
      await s.answer(span(1, 50))
    }
    return { s, c, notice, row: (n: number) => c.last().held!.items.find(x => x.id === `m${n}`)! }
  }

  it('a notice came since it was read: its rows are read again, once, with no other notice', async () => {
    const { s, c, notice, row } = await two()
    // Read in another window: the notice reads what is drawn alone.
    await notice(of('chat'))
    expect(s.byIds).toEqual([names(1, 50)])
    expect(row(51)).toMatchObject({ replies: 1, replies_unread: true })
    c.r.drawn(names(1, 100))
    c.r.drawn(names(1, 100))
    await s.answer({ messages: [], upto: 'u' })
    expect(s.byIds.slice(1)).toEqual([names(1, 100)])
    // One is no longer given: it was asked for all the same.
    await s.answer(span(1, 99).map(x => (x.pos > 50 ? { ...x, replies: 2, replies_unread: false } : x)))
    expect(row(51)).toMatchObject({ replies: 2, replies_unread: false })
    // Up and down again: nothing is asked until the next notice.
    c.r.drawn(names(1, 50))
    c.r.drawn(names(51, 100))
    expect(s.waiting).toBe(0)
  })

  it.each([['the record a card shows', of('inputs')], ['an agent', of('agents')], ['a stream that is back', undefined]])('however many notices came of %s, it is read again once', async (_, n) => {
    const { s, c, notice } = await two()
    for (let k = 0; k < 3; k++) await notice(n)
    expect(s.byIds).toEqual(Array(3).fill(names(1, 50)))
    c.r.drawn(names(51, 100))
    await s.answer({ messages: [], upto: 'u' })
    expect(s.byIds.slice(3)).toEqual([names(51, 100)])
    await s.answer(span(51, 100))
    c.r.drawn(names(1, 100))
    expect(s.waiting).toBe(0)
  })

  it('it comes into the view, or the notice comes, while a read is on its way: read after it', async () => {
    const { s, c, notice } = await two()
    await notice(of('chat'))
    void c.r.read(ALWAYS)
    await s.answer({ messages: [], upto: 'u' })
    c.r.drawn(names(51, 100))
    expect(s.waiting, 'the one on its way').toBe(1)
    c.r.heard(of('chat'))
    await s.answer(span(1, 50))
    await s.answer({ messages: [], upto: 'u' })
    expect(s.byIds[s.byIds.length - 1]).toEqual(names(51, 100))
    await s.answer(span(51, 100))
    expect(s.waiting).toBe(0)
    c.r.drawn(names(1, 50))
    expect(s.waiting, 'what the notice made old, though it was asked before it').toBe(1)
  })
})

describe('no answer (page.md 11): the list stays, and the read is owed (live.ts)', () => {
  it('catching up, and the rows read again by id, tell the reader', async () => {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(page(['a'], { upto: 'u1' }))
    const forward = expect(c.r.read(ALWAYS)).rejects.toBeInstanceOf(Unreachable)
    await s.answer(new Unreachable())
    await forward
    const rows = expect(c.r.read(ALWAYS)).rejects.toBeInstanceOf(Unreachable)
    await s.answer(page([], { upto: 'u1' }))
    await s.answer(new Unreachable())
    await rows
    expect([ids(c.last().held), c.last().error]).toEqual([['a'], undefined])
  })

  it('a page up or on is the scroll\'s to ask again, not owed', async () => {
    const s = service()
    const c = reads(s, 'x')
    void c.r.read(ALWAYS)
    await s.answer(page(['x'], { older: 'o1', newer: 'n1', upto: 'n1' }))
    const { held } = c.last()
    for (const ask of [() => c.r.older(held!), () => c.r.onward(held!)]) {
      const asked = s.asked.length
      for (let k = 1; k <= 2; k++) {
        const one = ask()
        expect(s.asked).toHaveLength(asked + k)
        await s.answer(new Unreachable())
        await one
      }
    }
    expect(c.last().held).toBe(held)
  })
})

describe('a failure the service answered with (page.md 11): the list that stands stays, and the page is told', () => {
  const fault = () => refused('http.500', 500)

  it('catching up, and the rows read again by id, tell the reader; the next read goes on from what is held', async () => {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(page(['a'], { upto: 'u1' }))
    const forward = expect(c.r.read(ALWAYS)).rejects.toBeInstanceOf(Refused)
    await s.answer(fault())
    await forward
    const rows = expect(c.r.read(ALWAYS)).rejects.toBeInstanceOf(Refused)
    await s.answer(page([], { upto: 'u1' }))
    await s.answer(fault())
    await rows
    expect(s.asked.slice(1)).toEqual([{ after: 'u1' }, { after: 'u1' }])
    expect([ids(c.last().held), c.last().error]).toEqual([['a'], undefined])
    void c.r.read(ALWAYS)
    await s.answer(page(['b'], { upto: 'u2' }))
    expect(ids(c.last().held)).toEqual(['a', 'b'])
  })

  it('a page up or on: the next scroll asks again', async () => {
    const s = service()
    const c = reads(s, 'x')
    void c.r.read(ALWAYS)
    await s.answer(page(['x'], { older: 'o1', newer: 'n1', upto: 'n1' }))
    const { held } = c.last()
    for (const ask of [() => c.r.older(held!), () => c.r.onward(held!)]) {
      const asked = s.asked.length
      for (let k = 1; k <= 2; k++) {
        const one = ask()
        expect(s.asked).toHaveLength(asked + k)
        await s.answer(fault())
        await one
      }
    }
    expect([c.last().held, c.unread.length]).toEqual([held, 4])
  })

  it('a list read anew from the newest', async () => {
    const s = service()
    let owed: Promise<void> = Promise.resolve()
    const seen: { held?: Held; error?: unknown }[] = []
    const r: Reads = new Reads({ read: s.read, byId: s.byId, again: () => void (owed = r.read(ALWAYS)), failed: () => {} }, undefined, (held, error) => seen.push({ held, error }))
    void r.read(ALWAYS)
    await s.answer(page(['a'], { upto: 'u1' }))
    r.newest()
    const told = expect(owed).rejects.toBeInstanceOf(Refused)
    await s.answer(fault())
    await told
    expect([ids(seen.at(-1)!.held), seen.at(-1)!.error]).toEqual([['a'], undefined])
    void r.read(ALWAYS)
    expect(s.asked.at(-1)).toEqual({})
  })

  it('a list no longer here is replaced', async () => {
    const s = service()
    const c = reads(s)
    void c.r.read(ALWAYS)
    await s.answer(page(['a'], { upto: 'u1' }))
    void c.r.read(ALWAYS)
    await s.answer(refused('http.403', 403))
    expect([c.last().held, c.last().error]).toEqual([undefined, expect.any(Refused)])
  })

  /** The list of a view of the page's own reader, its first page read: what the strip would say is `live.failure`. */
  async function shown() {
    const s = service()
    const live = new Live({ hidden: () => false }, () => 0)
    live.first()
    const seen: { held?: Held; error?: unknown }[] = []
    const r: Reads = new Reads({ read: s.read, byId: s.byId, again: () => reader.poke(), failed: (e, of) => reader.failed(e, of) }, 'x', (held, error) => seen.push({ held, error }))
    const reader = live.open({ kinds: ['chat'], read: life => r.read(life), heard: n => r.heard(n) })
    // Not at once: a view's reads keep a pause between them (live.ts).
    const read = () => {
      reader.poke()
      return vi.waitFor(() => expect(s.waiting).toBe(1))
    }
    await s.answer(page(['x'], { older: 'o1', newer: 'n1', upto: 'n1' }))
    return { s, r, live, last: () => seen.at(-1)!, up: () => r.older(seen.at(-1)!.held!), on: () => r.onward(seen.at(-1)!.held!), read }
  }

  it('a page up or on that is read takes back its own failure, and no other', async () => {
    const { s, live, last, up, on, read } = await shown()
    const [one, two, three] = [fault(), fault(), fault()]
    void up()
    await s.answer(one)
    expect(live.failure).toBe(one)
    void up()
    await s.answer(page(['w'], { older: 'o0' }))
    expect([ids(last().held), live.failure]).toEqual([['w', 'x'], undefined])
    // The rows read again by id fail, then a page each way.
    await read()
    await s.answer(one)
    void up()
    await s.answer(two)
    void on()
    await s.answer(three)
    void up()
    await s.answer(page(['v']))
    expect(live.failure).toBe(one)
    void on()
    await s.answer(page(['y'], { newer: 'n2', upto: 'n2' }))
    expect(live.failure).toBe(one)
    // What the reader reads is all of what is shown.
    await read()
    await s.answer([])
    expect(live.failure).toBeUndefined()
    void on()
    await s.answer(three)
    expect(live.failure).toBe(three)
    void on()
    await s.answer(page(['z'], { newer: 'n3', upto: 'n3' }))
    expect(live.failure).toBeUndefined()
  })

  it('the rows read again for one that came into the view: nothing is asked until the user or a notice does', async () => {
    const { s, r, live, last, up } = await shown()
    void up()
    await s.answer(page(['v', 'w']))
    const next = () => vi.waitFor(() => expect(s.waiting).toBe(1))
    // Longer than the pause between a view's reads.
    const quiet = async () => {
      await new Promise(done => setTimeout(done, READ_EVERY_MS * 2))
      expect(s.waiting).toBe(0)
    }
    r.drawn(['x'])
    live.notice({ kinds: ['chat'] })
    await next()
    await s.answer([m('x', 1)])
    r.drawn(['w', 'x'])
    await next()
    const [one, two] = [fault(), fault()]
    await s.answer(one)
    expect([ids(last().held), last().error, live.failure]).toEqual([['v', 'w', 'x'], undefined, one])
    await quiet()
    r.drawn(['v', 'w'])
    await quiet()
    // A notice reads what is drawn, once; so does "try again".
    live.notice({ kinds: ['chat'] })
    await next()
    await s.answer(two)
    expect(live.failure).toBe(two)
    await quiet()
    live.readAgain()
    await next()
    await s.answer([m('v', 1), { ...m('w', 2), replies: 2 }])
    expect(s.byIds).toEqual([['x'], ['w', 'x'], ['v', 'w'], ['v', 'w']])
    expect([last().held!.items.find(x => x.id === 'w')!.replies, live.failure]).toEqual([2, undefined])
    await quiet()
    // Read, a row that comes into the view asks again.
    r.drawn(['w', 'x'])
    await next()
  })

  it('a list no longer here takes back its failures: its frame says it', async () => {
    const { s, live, last, up } = await shown()
    void up()
    await s.answer(fault())
    void up()
    await s.answer(refused('http.404', 404))
    expect([last().held, last().error, live.failure]).toEqual([undefined, expect.any(Refused), undefined])
  })
})
