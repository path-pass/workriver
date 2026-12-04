// A view's read, kept live by the hub (live.ts): read when the view opens, again when a notice
// concerns it or the stream connects again, never two at once, never while hidden. What it
// showed stays while it reads again; a failed read is its own state, never an empty answer.
import { createContext, useCallback, useContext, useEffect, useRef, useState, useSyncExternalStore } from 'react'
import { SignedOut, Unreachable } from './client'
import type { Connection, Hub, Reader } from './live'
import type { Kind, ViewPlace } from './places'

export const HubContext = createContext<Hub | null>(null)

export function useHub(): Hub {
  const hub = useContext(HubContext)
  if (!hub) throw new Error('no hub: the page is put together in app/')
  return hub
}

/** Whether the stream is connected, and its last change. */
export function useConnection(): Connection {
  const hub = useHub()
  return useSyncExternalStore(hub.subscribe, () => hub.connection)
}

export interface Live<T> {
  /** What the last read gave, for this key; undefined before the first. */
  data: T | undefined
  /** The last read's failure, when it has no answer to show instead. */
  error: unknown
  /** Read again now (the "try again" of a failed read). */
  retry(): void
}

/**
 * The read `read` for the view named `key` (null: no view), of `kinds` at `place`. A new key is
 * a new view: what the old one showed is not shown for it.
 */
export function useLive<T>(key: string | null, kinds: readonly Kind[], place: ViewPlace, read: () => Promise<T>): Live<T> {
  const hub = useHub()
  const [state, setState] = useState<{ key: string | null; data?: T; error?: unknown }>({ key: null })
  const reader = useRef<Reader | null>(null)
  const latest = useRef(read)
  latest.current = read
  const placeKey = JSON.stringify(place)
  const kindsKey = kinds.join(',')
  useEffect(() => {
    if (key === null) return
    let live = true
    const r = hub.open({
      kinds: kindsKey.split(',') as Kind[],
      place: JSON.parse(placeKey) as ViewPlace,
      read: async () => {
        try {
          const data = await latest.current()
          if (live) setState({ key, data })
        } catch (e) {
          if (!live || e instanceof SignedOut) return
          // Offline, what was shown stays: the connection's bar says why it is not new.
          setState(s => (s.key === key && s.data !== undefined && e instanceof Unreachable ? s : { key, data: s.key === key ? s.data : undefined, error: e }))
        }
      },
    })
    reader.current = r
    return () => {
      live = false
      hub.closeView(r)
      reader.current = null
    }
  }, [hub, key, kindsKey, placeKey])
  const retry = useCallback(() => reader.current?.poke(), [])
  const mine = state.key === key
  return { data: mine ? state.data : undefined, error: mine ? state.error : undefined, retry }
}
