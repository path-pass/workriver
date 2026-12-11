// A project's to-dos (page.md 6.1, decision 129): what the list works out before it writes.
// A move is one write of one to-do's rank (W18 `todo rank`), in the order the service lists
// the open ones, (rank, id).
import type { Agent, Todo } from '../api/types'
import { rankAmong } from './words'

/** A move to send (the to-do and its new rank), or that no whole rank puts it there (`tied`: the two names it would go between). */
export type Move = { id: string; rank: number } | { id: string; tied: { above: string; below: string } }

const lt = (a: Todo, b: Todo) => (a.rank !== b.rank ? a.rank < b.rank : a.id < b.id)

/** The to-do `id` moved to just before `before` (null: to the end); null when that is where it is. */
export function moveTodo(list: Todo[], id: string, before: string | null): Move | null {
  const x = list.find(t => t.id === id)
  if (!x || before === id) return null
  const k = list.indexOf(x)
  if ((before === null && k === list.length - 1) || (before !== null && list[k + 1]?.id === before)) return null
  const rest = list.filter(t => t.id !== id)
  const at = before === null ? rest.length : rest.findIndex(t => t.id === before)
  if (at < 0) return null
  const above = rest[at - 1]
  const below = rest[at]
  const rank = rankAmong(x, lt, above, below)
  return rank === null ? { id, tied: { above: above!.id, below: below!.id } } : { id, rank }
}

/** The to-do `id` moved one place up (-1) or down (1); null off either end. */
export function stepTodo(list: Todo[], id: string, by: -1 | 1): Move | null {
  const k = list.findIndex(t => t.id === id)
  const to = k + by
  if (k < 0 || to < 0 || to >= list.length) return null
  return moveTodo(list, id, by < 0 ? list[to]!.id : (list[to + 1]?.id ?? null))
}

/** Who added a to-do: the user ("you"), or the agent by its name; one the page does not list, by its id's first 8. */
export function addedBy(t: Todo, agents: ReadonlyMap<string, Agent> | undefined): { you: true } | { you: false; name: string } {
  if (t.added_by.kind === 'user') return { you: true }
  const id = t.added_by.agent
  return { you: false, name: agents?.get(id)?.name ?? id.slice(0, 8) }
}
