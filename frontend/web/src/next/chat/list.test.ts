import { describe, expect, it } from 'vitest'
import type { ChatPage, Message } from '../api/types'
import { after, before, forward, start } from './list'

/** A message `id`, placed at `pos` or not placed (null). */
function m(id: string, pos: number | null): Message {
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
const page = (messages: Message[], p: Partial<ChatPage> = {}): ChatPage => ({ messages, hub: { n: 1, machine: 'm' }, upto: 'u', ...p })
const ids = (ms: Message[]) => ms.map(x => x.id)

describe('the list of a conversation', () => {
  it('a page from the newest is the list, oldest first, at the end', () => {
    const h = start(page([m('a', 1), m('b', 2), m('t', null)], { older: 'o1', upto: 'u1' }))
    expect(ids(h.items)).toEqual(['a', 'b', 't'])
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

  it('a placed message goes before the unplaced tail', () => {
    const h = start(page([m('a', 1), m('t', null)]))
    expect(ids(after(h, page([m('b', 2)])).items)).toEqual(['a', 'b', 't'])
  })

  it('a message given unplaced comes again at its place, once', () => {
    const h = start(page([m('a', 1), m('u', null)]))
    const g = after(h, page([m('m', 2), m('u', 3)]))
    expect(ids(g.items)).toEqual(['a', 'm', 'u'])
    expect(g.items[2]!.pos).toBe(3)
  })

  it('the tail keeps the order it was given in', () => {
    const h = start(page([m('a', 1), m('t2', null), m('t1', null)]))
    expect(ids(after(h, page([m('t3', null)])).items)).toEqual(['a', 't2', 't1', 't3'])
  })
})
