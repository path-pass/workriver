import { describe, expect, it } from 'vitest'
import type { ChatPage, Message } from '../api/types'
import { after, before, forward, reread, start } from './list'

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
    expect(h).toMatchObject({ older: 'o1', upto: 'u1', end: true })
  })

  it('a page around a message that does not reach the newest is not at the end', () => {
    const h = start(page([m('a', 1), m('b', 2)], { older: 'o1', newer: 'u1', upto: 'u1' }))
    expect(h.end).toBe(false)
  })

  it('an older page goes above, and the first index moves by what was added there', () => {
    const h = start(page([m('c', 3), m('d', 4)], { older: 'o1', upto: 'u1' }))
    const g = before(h, page([m('a', 1), m('b', 2)], { older: 'o0', upto: 'x' }))
    expect(ids(g.items)).toEqual(['a', 'b', 'c', 'd'])
    expect(g.first).toBe(h.first - 2)
    // Going back changes neither the forward position nor the end.
    expect(g).toMatchObject({ older: 'o0', upto: 'u1', end: true })
  })

  it('the last older page says nothing older remains', () => {
    const h = start(page([m('b', 2)], { older: 'o1' }))
    expect(before(h, page([m('a', 1)])).older).toBeUndefined()
  })

  it('a forward page goes below and holds its upto; the end is where no newer is', () => {
    const h = start(page([m('a', 1)], { newer: 'n1', upto: 'n1' }))
    const g = after(h, page([m('b', 2), m('c', 3)], { newer: 'n2', upto: 'n2' }))
    expect(ids(g.items)).toEqual(['a', 'b', 'c'])
    expect(g).toMatchObject({ upto: 'n2', end: false, first: h.first })
    const k = after(g, page([m('d', 4)], { upto: 'u3' }))
    expect(k).toMatchObject({ upto: 'u3', end: true })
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
})

describe('the names of the ids in the held texts (page.md 3.4)', () => {
  it('every page brings its map, joined into one; a later page wins', () => {
    const at = (n: number) => m(`m${n}`, n)
    let h = start(page([at(5), at(6)], { older: 'o', names: { a: { kind: 'agent', name: 'w1' } } }))
    h = before(h, page([at(3), at(4)], { names: { b: { kind: 'not_here' } } }))
    h = after(h, page([at(7)], { names: { a: { kind: 'agent', name: 'w2' } } }))
    expect(h.names).toEqual({ a: { kind: 'agent', name: 'w2' }, b: { kind: 'not_here' } })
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
      ['a', 'in_progress', undefined],
      ['b', undefined, undefined],
      ['c', undefined, 2],
    ])
    expect(now.first).toBe(h.first)
    expect(now.items[1]).toBe(h.items[1])
    expect(reread(h, [m('b', 2)])).toBe(h)
  })
})
