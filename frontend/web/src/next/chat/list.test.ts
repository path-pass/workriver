import { describe, expect, it } from 'vitest'
import type { ChatPage, Message } from '../api/messages'
import { after, before, forward, keep, older, reread, start } from './list'

/** A message `id` at `pos`. */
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
const page = (messages: Message[], p: Partial<ChatPage> = {}): ChatPage => ({ messages, upto: 'u', ...p })
const ids = (ms: Message[]) => ms.map(x => x.id)

describe('the list of a conversation', () => {
  it('a page from the newest is the list, oldest first, at the end', () => {
    const h = start(page([m('a', 1), m('b', 2), m('c', 3)], { older: 'o1', upto: 'u1' }))
    expect(ids(h.items)).toEqual(['a', 'b', 'c'])
    expect([older(h), forward(h), h.end]).toEqual(['o1', 'u1', true])
  })

  it('a page around a message that does not reach the newest is not at the end', () => {
    const h = start(page([m('a', 1), m('b', 2)], { older: 'o1', newer: 'u1', upto: 'u1' }))
    expect(h.end).toBe(false)
  })

  it('an older page goes above', () => {
    const h = start(page([m('c', 3), m('d', 4)], { older: 'o1', upto: 'u1' }))
    const g = before(h, page([m('a', 1), m('b', 2)], { older: 'o0', upto: 'x' }))
    expect(ids(g.items)).toEqual(['a', 'b', 'c', 'd'])
    // Going back changes neither the forward position nor the end.
    expect([older(g), forward(g), g.end]).toEqual(['o0', 'u1', true])
  })

  it('the last older page says nothing older remains', () => {
    const h = start(page([m('b', 2)], { older: 'o1' }))
    expect(older(before(h, page([m('a', 1)])))).toBeUndefined()
  })

  it('a forward page goes below and holds its upto; the end is where no newer is', () => {
    const h = start(page([m('a', 1)], { newer: 'n1', upto: 'n1' }))
    const g = after(h, page([m('b', 2), m('c', 3)], { newer: 'n2', upto: 'n2' }))
    expect(ids(g.items)).toEqual(['a', 'b', 'c'])
    expect([forward(g), g.end]).toEqual(['n2', false])
    const k = after(g, page([m('d', 4)], { upto: 'u3' }))
    expect([forward(k), k.end]).toEqual(['u3', true])
    // Once it reached the newest it stays there: a catching up that stopped between pages goes on.
    expect(after(k, page([m('e', 5)], { newer: 'n5', upto: 'n5' })).end).toBe(true)
  })

  it('the next forward read goes from the position the page gave for it: newer while more remains, else its upto', () => {
    const h = start(page([m('a', 1)], { newer: 'n1', upto: 'u1' }))
    expect(forward(h)).toBe('n1')
    const g = after(h, page([m('b', 2)], { upto: 'u2' }))
    expect(forward(g)).toBe('u2')
    // An older page changes neither.
    expect(forward(before(h, page([m('z', 0)])))).toBe('n1')
  })

  it('a message given again is held once, as it was given last', () => {
    const h = start(page([m('a', 1), m('b', 2)]))
    const again = { ...m('b', 2), text: 'edited' }
    const g = after(h, page([again, m('c', 3)]))
    expect(ids(g.items)).toEqual(['a', 'b', 'c'])
    expect(g.items[1]!.text).toBe('edited')
  })

  it('an older page read later gives a message as it is now, held where the conversation’s order puts it', () => {
    // Pages read on from 3: then a page read back gives 2 and 3 again, 3 edited since.
    const h = after(after(start(page([m('3', 3), m('4', 4)], { older: 'b3', newer: 'f4', upto: 'f4' })), page([m('5', 5), m('6', 6)], { older: 'b5', newer: 'f6', upto: 'f6' })), page([m('7', 7), m('8', 8)], { older: 'b7', upto: 'f8' }))
    const g = before(h, page([m('2', 2), { ...m('3', 3), text: 'edited' }], { older: 'b2', newer: 'f3', upto: 'f3' }))
    expect(ids(g.items)).toEqual(['2', '3', '4', '5', '6', '7', '8'])
    expect(g.items[1]!.text).toBe('edited')
    expect(g.items.filter(x => x.id === '3')).toHaveLength(1)
  })
})

describe('pages kept and dropped', () => {
  // Three pages: back from the newest, then two older ones.
  const three = () => {
    let h = start(page([m('e', 5), m('f', 6)], { older: 'b5', upto: 'f6' }))
    h = before(h, page([m('c', 3), m('d', 4)], { older: 'b3', newer: 'f4', upto: 'f4' }))
    return before(h, page([m('a', 1), m('b', 2)], { newer: 'f2', upto: 'f2' }))
  }

  it('the list goes on from its edge pages, each by the position that page gave', () => {
    const h = three()
    expect([older(h), forward(h)]).toEqual([undefined, 'f6'])
    // The top page dropped: back from the position the page now first gave.
    const t = keep(h, 1, 2)
    expect(ids(t.items)).toEqual(['c', 'd', 'e', 'f'])
    expect([older(t), forward(t), t.end]).toEqual(['b3', 'f6', true])
  })

  it('a page dropped below means the list no longer reaches the newest; it goes on from the position the page now last gave', () => {
    const b = keep(three(), 0, 1)
    expect(ids(b.items)).toEqual(['a', 'b', 'c', 'd'])
    expect([older(b), forward(b), b.end]).toEqual([undefined, 'f4', false])
    // Read on again to the newest: it reaches it again.
    expect(after(b, page([m('e', 5), m('f', 6)], { older: 'b5', upto: 'f6' })).end).toBe(true)
  })

  it('keeping every page is the same list', () => {
    const h = three()
    expect(keep(h, 0, 2)).toBe(h)
  })

  it('a page dropped takes its names with it', () => {
    let h = start(page([m('c', 3)], { older: 'b3', names: { x: { kind: 'not_here' } } }))
    h = before(h, page([m('a', 1)], { names: { y: { kind: 'not_here' } } }))
    expect(keep(h, 1, 1).names).toEqual({ x: { kind: 'not_here' } })
  })

  it('a message given again by a later page is held in that page alone; a page left with none is dropped', () => {
    const h = start(page([m('a', 1), m('b', 2)], { newer: 'f2', upto: 'f2' }))
    const g = after(h, page([m('a', 1), m('b', 2)], { older: 'b1', newer: 'f2b', upto: 'f2b' }))
    expect(g.pages.length).toBe(1)
    expect(forward(g)).toBe('f2b')
  })

  it('an empty forward page moves the last page on, and adds no page', () => {
    const h = start(page([m('a', 1)], { upto: 'f1' }))
    const g = after(h, page([], { upto: 'f1' }))
    expect(g.pages.length).toBe(1)
    expect([forward(g), g.end]).toEqual(['f1', true])
  })
})

describe('the names of the ids in the held texts (page.md 3.4)', () => {
  it('every page brings its map, joined into one; a later page wins', () => {
    const at = (n: number) => m(`m${n}`, n)
    let h = start(page([at(5), at(6)], { older: 'o', names: { a: { kind: 'agent', name: 'w1' } } }))
    h = before(h, page([at(3), at(4)], { names: { b: { kind: 'not_here' } } }))
    h = after(h, page([at(7)], { names: { a: { kind: 'agent', name: 'w2' } } }))
    expect(h.names).toEqual({ a: { kind: 'agent', name: 'w2' }, b: { kind: 'not_here' } })
    // By when it was read, not where it is: an older page read last wins.
    h = before(h, page([at(2)], { names: { a: { kind: 'agent', name: 'w3' } } }))
    expect(h.names!.a).toEqual({ kind: 'agent', name: 'w3' })
    expect(start(page([at(1)])).names).toBeUndefined()
  })
})

describe('a held message read again', () => {
  const said = (word: NonNullable<Message['delivery']>['word']) => ({ kind: 'message', agent: 'a', word, reason: null, beside: null, since: null, take_back: null }) as const
  it('is replaced whole by the later reading of it; the order and positions stay; nothing changed is the same list', () => {
    const a = { ...m('a', 1), delivery: said('not_delivered') }
    const h = start(page([a, m('b', 2), m('c', 3)]))
    const now = reread(h, [{ ...a, delivery: said('in_progress') }, { ...m('c', 3), replies: 2 }])
    expect(now.items.map(x => [x.id, x.delivery?.word, x.replies])).toEqual([
      ['a', 'in_progress', null],
      ['b', undefined, null],
      ['c', undefined, 2],
    ])
    expect(now.items[1]).toBe(h.items[1])
    expect(reread(h, [m('b', 2)])).toBe(h)
  })
})
