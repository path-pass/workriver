// A view's read, kept live by the hub (live.ts): read when the view opens, again when a notice
// concerns it or the stream connects again, never two at once, never while hidden.
//
// - **A view shows the answer to its latest read**, and nothing arrives after it closed: an
//   answer for a key that is no longer the view's is dropped.
// - What it showed stays while it reads again, and while the service cannot be reached (the
//   connection's bar says why it is not new).
// - **A read the service answered with a refusal (missing, not the reader's, a fault)
//   replaces what was shown**: the view draws its frame (section 11), never stale content and
//   its stale actions.
import { createContext, useCallback, useContext, useEffect, useRef, useState, useSyncExternalStore } from 'react'
import { SignedOut, Unreachable } from './client'
import { Stopped, type Connection, type Hub, type Life, type Reader } from './live'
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
export function useLive<T>(key: string | null, kinds: readonly Kind[], place: ViewPlace, read: (life: Life) => Promise<T>): Live<T> {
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
      read: async life => {
        try {
          const data = await latest.current(life)
          if (live) setState({ key, data })
        } catch (e) {
          // Stopped: the view closed or hid; what it shows stays, and the hub owes it a read.
          if (e instanceof Stopped) throw e
          if (!live || e instanceof SignedOut) return
          // Offline, what was shown stays; a refusal replaces it with its frame.
          setState(s => (s.key === key && s.data !== undefined && e instanceof Unreachable ? s : { key, error: e }))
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
