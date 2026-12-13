// What the user opened in a conversation's rows (page.md 7.1): kept by message id outside the
// rows, so a row dropped with its page and read again on the way back shows it as it was. One
// per conversation shown (`Channel`), gone with it. A row's part keeps its own under its own
// name (`key`): "show all" keeps the whole text it read. A part put back to its default keeps
// nothing. An output list (5.3) uses its own bounded instance, by sequence number.
import { createContext, useCallback, useContext, useSyncExternalStore } from 'react'

export class Opened {
  private readonly held = new Map<string, unknown>()
  private readonly told = new Set<() => void>()

  constructor(private readonly capacity = Infinity) {}

  get(id: string, key: string): unknown {
    return this.held.get(`${key}\u0000${id}`)
  }

  set(id: string, key: string, value: unknown) {
    const k = `${key}\u0000${id}`
    if (value === undefined) this.held.delete(k)
    else this.held.set(k, value)
    if (this.held.size > this.capacity) this.held.delete(this.held.keys().next().value!)
    for (const f of this.told) f()
  }

  readonly subscribe = (f: () => void) => {
    this.told.add(f)
    return () => void this.told.delete(f)
  }
}

export const OpenedContext = createContext<Opened | null>(null)

/**
 * A row's part's open state, by its message's id: as `useState`, kept outside the row. `first`
 * is the part's default, one value for every row (a constant): set back to it, the part keeps
 * nothing.
 */
export function useOpened<T>(id: string, key: string, first: T): [T, (value: T) => void] {
  return useOpenedIn(useContext(OpenedContext)!, id, key, first)
}

export function useOpenedIn<T>(opened: Opened, id: string, key: string, first: T): [T, (value: T) => void] {
  const value = useSyncExternalStore(opened.subscribe, () => opened.get(id, key)) as T | undefined
  const set = useCallback((v: T) => opened.set(id, key, Object.is(v, first) ? undefined : v), [opened, id, key, first])
  return [value ?? first, set]
}
