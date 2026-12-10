// What the input box sends (page.md 3.4 (b), 7.1, 14.2) and how a post is held and sent again
// (outbox.ts).
import { describe, expect, it, vi } from 'vitest'
import { Unreachable } from '../api/client'
import type { Post } from '../api/conversation'
import type { Message, Resolved } from '../api/types'
import { namedAgents, outgoing, problem, typedNames } from './compose'
import { Outbox, pendingId } from './outbox'

const T = 'aaaaaaaa-0000-7000-8000-000000000001'
const I = 'bbbbbbbb-0000-7000-8000-000000000002'
const W = 'cccccccc-0000-7000-8000-000000000003'
const resolved = new Map<string, Resolved>([
  ['i14#5', { name: 'i14#5', kind: 'task', id: T, title: 't' }],
  ['i14', { name: 'i14', kind: 'intent', id: I, title: 'i' }],
  ['i99', { name: 'i99', kind: 'not_here' }],
])
const agents = [
  { id: W, name: 'worker-3' },
  { id: 'w12', name: 'worker-12' },
]

describe('names typed', () => {
  it('finds i14 and i14#5 as words, not inside code, a path, a longer word or a reference', () => {
    const text = 'see i14#5 and i14, not ai14 or i14x or src/i14 or `i14#5`\n```\ni14\n```\nlast i3'
    expect(typedNames(text).map(f => f.written)).toEqual(['i14#5', 'i14', 'i3'])
  })

  it('sends a task as its reference and an intent as its bare id; a name that resolves to nothing as written', () => {
    expect(outgoing('do i14#5 of i14, not i99', resolved, [])).toBe(`do <#task:${T}> of ${I}, not i99`)
  })

  it('sends an agent named by "@" or by its name as a reference, the longer name first, never in code', () => {
    expect(namedAgents('ask @worker-3 and worker-12; not worker-30 or `worker-3`', agents).map(a => a.written)).toEqual(['@worker-3', 'worker-12'])
    expect(outgoing('ask @worker-3 about i14#5', resolved, agents)).toBe(`ask <@agent:${W}> about <#task:${T}>`)
  })
})

describe("a post's limits (14.2)", () => {
  const file = (name: string, size: number) => ({ name, size }) as File
  it('a post always has a text: files alone are refused', () => {
    expect(problem('  \n', [file('a.png', 1)])).toEqual({ kind: 'noText' })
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

describe('the outbox', () => {
  const post = (draft: string): Post => ({ to: { channel: 'intent', id: 'i' }, text: draft, draft, files: [] })
  const row = (draft: string) => ({ id: pendingId(draft), draft }) as Message
  const settle = () => new Promise(r => setTimeout(r, 0))

  it('draws each post at once and never waits for an earlier one', async () => {
    const answers: ((v: unknown) => void)[] = []
    const send = vi.fn(() => new Promise(r => answers.push(r)))
    const o = new Outbox(send)
    o.add(post('a'), row('a'))
    o.add(post('b'), row('b'))
    expect(send).toHaveBeenCalledTimes(2)
    expect(o.snapshot().map(p => [p.post.draft, p.state])).toEqual([
      ['a', 'sending'],
      ['b', 'sending'],
    ])
    answers[1]!({})
    await settle()
    expect(o.snapshot().map(p => p.state)).toEqual(['sending', 'sent'])
  })

  it('holds a post the service did not answer, and sends it again under the same draft id when the stream is back', async () => {
    const send = vi.fn().mockRejectedValueOnce(new Unreachable()).mockResolvedValue({})
    const o = new Outbox(send)
    o.add(post('a'), row('a'))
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
    o.add(post('a'), row('a'))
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

  it('lets go of a post once the list shows it written, by its draft id', () => {
    const o = new Outbox(() => new Promise(() => {}))
    o.add(post('a'), row('a'))
    o.add(post('b'), row('b'))
    o.written([{ id: 'm9', draft: 'a' } as Message])
    expect(o.snapshot().map(p => p.post.draft)).toEqual(['b'])
  })
})
