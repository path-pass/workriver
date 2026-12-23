import { expect, it } from 'vitest'
import { ALWAYS } from '../../api/live'
import type { OutputItem, OutputPage } from '../../api/wire'
import { after, before, start, type Held } from './held'
import { blockId, blocks } from './blocks'
import { OutputReads } from './reads'

const item = (generation: number, seq: number) => ({
  file: generation === 2 ? 'b' : 'a', generation, seq, turn: 1, kind: 'notice', at: 't',
  body: { text: String(seq), level: 'info' },
})
const order = (h: Held) => h.items.map(r => [r.file, r.generation, r.seq])

it('one_history keeps earlier rows, late rows in the middle and the return to the first file', () => {
  const middle = start({ items: [item(2, 1), item(2, 2)], older: 'before', upto: 'two' })
  const later = after(middle, { items: [item(3, 2), item(3, 3)], upto: 'three' })
  const late = after(later, { items: [item(1, 1), item(2, 3)], upto: 'more' })
  const old = before(late, { items: [item(1, 1), item(1, 2), item(2, 1)], upto: 'old' })
  expect(order(old)).toEqual([
    ['a', 1, 1], ['a', 1, 2], ['b', 2, 1], ['b', 2, 2], ['b', 2, 3], ['a', 3, 2], ['a', 3, 3],
  ])
  expect(old.upto).toBe('more')
  expect(old.made).toBe(middle.made)
})

it('one_history gives each block a distinct key even with reused numbers and item ids', () => {
  const all = [1, 2, 3].flatMap(g => {
    const r = item(g, 1)
    return [
      r, { ...r, seq: 2, unreadable: true }, { ...r, seq: 3, large: { body: 5000000, raw: 0 } },
      { ...r, seq: 4, kind: 'message', body: { item: 'same', text: 'ok' } },
      { ...r, seq: 5, kind: 'tool', body: { item: 'same', phase: 'started', tool: 'command' } },
      { ...r, seq: 6, kind: 'unknown' },
      { ...r, seq: 7, kind: 'message', body: { text: 'unnamed' } },
    ]
  })
  const ids = blocks(all).map(blockId)
  expect(new Set(ids).size).toBe(all.length)
  for (const r of all) {
    const key = (row: OutputItem) => blockId(blocks([row])[0]!)
    expect(key(r)).not.toBe(key({ ...r, file: 'different' }))
    expect(key(r)).not.toBe(key({ ...r, generation: 8 }))
    if (!('item' in r.body)) expect(key(r)).not.toBe(key({ ...r, seq: 100 }))
  }
})

it('one_history keeps a message key when an older page adds its first delta', () => {
  const whole = { ...item(1, 2), kind: 'message', body: { item: 'm', text: 'hello' } }
  const older = { ...item(1, 1), kind: 'delta', body: { item: 'm', of: 'message', text: 'hel' } }
  const joined = blocks([older, whole])
  expect(joined).toMatchObject([{ kind: 'text', text: 'hello', from: 1, raw: 2 }])
  expect(joined.map(blockId)).toEqual(blocks([whole]).map(blockId))
})

it('one_history keeps a tool result key when an older page adds its first output delta', () => {
  const result = { ...item(1, 2), kind: 'tool', body: { item: 'c', tool: 'command', phase: 'completed' } }
  const older = { ...item(1, 1), kind: 'delta', body: { item: 'c', of: 'output', text: 'done' } }
  const joined = blocks([older, result])
  expect(joined).toMatchObject([{ kind: 'tool', text: 'done', from: 2, raw: 2 }])
  expect(joined.map(blockId)).toEqual(blocks([result]).map(blockId))
})

it('one_history keeps reasoning, message and tool text separate when starts reuse a turn and item', () => {
  const rows = [1, 2].flatMap(g => [
    { ...item(g, 1), kind: 'reasoning', body: { item: 'same', text: `plan ${g}` } },
    { ...item(g, 2), kind: 'message', body: { item: 'same', text: `reply ${g}` } },
    { ...item(g, 3), kind: 'delta', body: { item: 'same', of: 'output', text: `out ${g}` } },
    { ...item(g, 4), kind: 'tool', body: { item: 'same', tool: 'command', phase: 'completed' } },
  ])
  const drawn = blocks(rows)
  expect(drawn).toMatchObject([
    { kind: 'thinking', text: 'plan 1' }, { kind: 'text', text: 'reply 1' }, { kind: 'tool', text: 'out 1' },
    { kind: 'thinking', text: 'plan 2' }, { kind: 'text', text: 'reply 2' }, { kind: 'tool', text: 'out 2' },
  ])
  expect(new Set(drawn.map(blockId)).size).toBe(6)
})

it('one_history discards a stale older answer after a new view opens', async () => {
  let finish!: (p: OutputPage) => void
  const old = new Promise<OutputPage>(resolve => { finish = resolve })
  const seen: Held[] = []
  const reader = new OutputReads({
    read: async way => 'before' in way ? old : { items: [item(2, 1)], older: 'top', upto: 'end' },
    again: () => {},
  }, h => { if (h) seen.push(h) })
  await reader.read(ALWAYS)
  const pending = reader.older('b/2/1')
  reader.close()
  finish({ items: [item(1, 1)], upto: 'first' })
  await pending
  expect(seen.map(order)).toEqual([[['b', 2, 1]]])
})
