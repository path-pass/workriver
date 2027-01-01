import { describe, expect, it } from 'vitest'
import type { Message } from '../api/messages'
import { betweenAgents, fold, isFold, type Folding } from './fold'
import type { Page } from './list'

type Who = Message['author']
const user: Who = { kind: 'user' }
const system: Who = { kind: 'system' }
const agent: Who = { kind: 'agent', agent: 'w' }
let pos = 0
const m = (id: string, author: Who = user, recipient: string | null = 'teamlead', o: Partial<Message> = {}): Message => ({
  id, project: 'p', place: { channel: { kind: 'intent', id: 'i1' }, root: null }, author, kind: 'text', text: id, long: false, record: null, recipient,
  created_at: '', pos: ++pos, replies: null, replies_shown: null, draft: null, attachments: [], ...o,
})
const between = (id: string, o: Partial<Message> = {}) => m(id, agent, 'manager', o)
const page = (items: Message[], older?: string): Page => ({ items, older, forward: 'f', read: 0 })
const F: Folding = { all: false, opened: new Set(), headed: false }
/** The rows as they are drawn: a message by its id, a run as its ids in brackets. */
const drawn = (pages: Page[], f: Partial<Folding> = {}, end = true) => {
  const { rows, sizes } = fold(pages, end, { ...F, ...f })
  return { rows: rows.map(r => (isFold(r) ? `[${r.folded.join()}${r.more ? '+' : ''}]` : r.id)), sizes, keys: rows.filter(isFold).map(r => r.id) }
}

describe('a message between agents', () => {
  it.each([
    [user, 'teamlead', false], [user, 'agent:w', false], [user, 'manager', false],
    [agent, 'human', false], [system, 'human', false], [agent, null, false], [system, null, false],
    [agent, 'manager', true], [agent, 'teamlead', true], [agent, 'agent:x', true],
    [system, 'manager', true], [system, 'teamlead', true], [system, 'agent:x', true],
  ])('%o to %s: %s', (author, to, is) => expect(betweenAgents(m('x', author, to))).toBe(is))
})

describe('the rows drawn', () => {
  it('has each run as one line where it is, and everything with the switch on', () => {
    const p = [page([m('a'), between('b'), between('c'), m('d', agent, 'human'), between('e')])]
    expect(drawn(p)).toEqual({ rows: ['a', '[b,c]', 'd', '[e]'], sizes: [4], keys: ['folded:d', 'folded:end'] })
    expect(drawn(p, { all: true })).toEqual({ rows: ['a', 'b', 'c', 'd', 'e'], sizes: [5], keys: [] })
  })

  it('opens a run alone; one that joins it later is a line of its own', () => {
    const p = [page([between('a'), m('b'), between('c'), between('d')])]
    expect(drawn(p, { opened: new Set(['c']) }).rows).toEqual(['[a]', 'b', 'c', '[d]'])
  })

  it('keeps the message the address names, an open root, and a root with a reply that is shown', () => {
    const p = [page([between('root'), between('at'), between('quiet', { replies: 3, replies_shown: 0 }), between('asked', { replies: 3, replies_shown: 1 })])]
    expect(drawn(p, { at: 'at', root: 'root' }).rows).toEqual(['root', 'at', '[quiet]', 'asked'])
  })

  it("leaves a task's own first message out of its thread, whose head says it, unless the address names it", () => {
    const task = m('t', agent, null, { kind: 'system', record: { kind: 'task', id: 't' } as Message['record'] })
    expect(drawn([page([task, m('b')])], { root: 't', headed: true })).toEqual({ rows: ['b'], sizes: [1], keys: [] })
    expect(drawn([page([task, m('b')])], { root: 't', headed: true, at: 't' }).rows).toEqual(['t', 'b'])
    expect(drawn([page([task, m('b')])], { root: 't' }).rows, 'no head').toEqual(['t', 'b'])
    expect(drawn([page([task, m('b')])]).rows, 'in the channel').toEqual(['t', 'b'])
  })

  it('draws one card of a delivery of several texts, the one to the teamlead, on whatever pages they lie; another only when the address names it', () => {
    const delivered = (id: string, to: string | null) => m(id, agent, to, { kind: 'system', record: { kind: 'delivered', id: 't' } as Message['record'] })
    const p = [page([m('a'), delivered('one', 'teamlead'), delivered('two', null)]), page([delivered('three', null)]), page([between('b'), m('c')])]
    expect(drawn(p)).toEqual({ rows: ['a', '[one,b]', 'c'], sizes: [1, 0, 2], keys: ['folded:c'] })
    expect(drawn(p, { all: true })).toEqual({ rows: ['a', 'one', 'b', 'c'], sizes: [2, 0, 2], keys: [] })
    expect(drawn(p, { all: true, at: 'three' }).rows).toEqual(['a', 'one', 'three', 'b', 'c'])
  })

  it('counts a run over pages as one, of the page of its last message, and says where there may be more', () => {
    const p = [page([between('a')], 'older'), page([between('b'), m('c'), between('d')])]
    expect(drawn(p, {}, false)).toEqual({ rows: ['[a,b+]', 'c', '[d+]'], sizes: [0, 3], keys: ['folded:c', 'folded:end'] })
    // A page above it leaves its key: the line stays the same row.
    expect(drawn([page([m('z')]), ...p.map(x => ({ ...x, older: undefined }))])).toEqual({ rows: ['z', '[a,b]', 'c', '[d]'], sizes: [1, 0, 3], keys: ['folded:c', 'folded:end'] })
    expect(drawn([page([between('a')], 'older')], {}, true).rows).toEqual(['[a+]'])
  })
})
