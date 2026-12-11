import { describe, expect, it } from 'vitest'
import type { Agent, Todo } from '../api/types'
import { addedBy, moveTodo, stepTodo } from './roadmap'

const todo = (id: string, rank: number, over: Partial<Todo> = {}): Todo => ({
  id,
  project: 'p',
  title: id,
  text: '',
  size: null,
  rank,
  added_by: { kind: 'user' },
  state: 'open',
  intent: null,
  created_at: '2026-12-01 10:00:00',
  updated_at: '2026-12-01 10:00:00',
  ...over,
})

describe('a to-do moved (W18 order)', () => {
  const list = [todo('a', 1), todo('b', 2), todo('c', 5)]

  it('to the top takes a rank before the first', () => {
    expect(moveTodo(list, 'c', 'a')).toEqual({ id: 'c', rank: 0 })
  })

  it('to the end takes a rank after the last', () => {
    expect(moveTodo(list, 'a', null)).toEqual({ id: 'a', rank: 6 })
  })

  it('between two with room takes the middle', () => {
    expect(moveTodo(list, 'a', 'c')).toEqual({ id: 'a', rank: 3 })
  })

  it('between two that share a rank is placed by its id, or not at all', () => {
    const tied = [todo('a', 1), todo('m', 2), todo('n', 2), todo('z', 3)]
    // The service orders to-dos by (rank, id): `z` after `m` and before `n`, both rank 2, cannot be.
    expect(moveTodo(tied, 'z', 'n')).toEqual({ id: 'z', tied: { above: 'm', below: 'n' } })
    // `a` between `m` and `n`: no whole rank puts `a` after `m` (rank 2, a < m).
    expect(moveTodo(tied, 'a', 'n')).toEqual({ id: 'a', tied: { above: 'm', below: 'n' } })
  })

  it('to its own place, or by a step off either end, is no move', () => {
    expect(moveTodo(list, 'b', 'b')).toBeNull()
    expect(moveTodo(list, 'b', 'c')).toBeNull()
    expect(moveTodo(list, 'x', 'a')).toBeNull()
  })

  it('by one step up and down (Alt+↑/↓)', () => {
    expect(stepTodo(list, 'b', -1)).toEqual({ id: 'b', rank: 0 })
    expect(stepTodo(list, 'b', 1)).toEqual({ id: 'b', rank: 6 })
    expect(stepTodo(list, 'a', -1)).toBeNull()
    expect(stepTodo(list, 'c', 1)).toBeNull()
  })
})

describe('who added a to-do', () => {
  const agents = new Map<string, Agent>([['ag-1', { id: 'ag-1', name: 'mgr' } as Agent]])

  it('is the user, or the agent by its name, or by its short id when the page does not list it', () => {
    expect(addedBy(todo('a', 1), agents)).toEqual({ you: true })
    expect(addedBy(todo('a', 1, { added_by: { kind: 'agent', agent: 'ag-1' } }), agents)).toEqual({ you: false, name: 'mgr' })
    expect(addedBy(todo('a', 1, { added_by: { kind: 'agent', agent: '0192abcd-0000-7000-8000-000000000000' } }), agents)).toEqual({ you: false, name: '0192abcd' })
    expect(addedBy(todo('a', 1, { added_by: { kind: 'agent', agent: 'ag-1' } }), undefined)).toEqual({ you: false, name: 'ag-1' })
  })
})
