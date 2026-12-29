// A view's read, kept live by `Live` (live.ts): read when the view opens, again on a notice of a
// kind it reads or when the stream connects again, never two at once, never while hidden.
//
// - **A view shows the answer to its latest read**, and nothing arrives after it closed: an
//   answer for a key that is no longer the view's is dropped.
// - What it showed stays while it reads again, while the service cannot be reached, and when the
//   service answers with a failure, with whatever the user is writing in it: the strip at the foot
//   says why it is not new (live.ts). A read without an answer is made again there.
// - **What is no longer here, or no longer the reader's, is not shown any more**: the view draws
//   its frame (section 11), as it does for a failure with nothing shown yet.
import { createContext, useCallback, useContext, useEffect, useRef, useState, useSyncExternalStore } from 'react'
import { isNotHere, SignedOut, Unreachable } from './client'
import { Stopped, type Connection, type Life, type Live, type Reader } from './live'
import type { Kind } from './stream'

export const LiveContext = createContext<Live | null>(null)

export function useLiveContext(): Live {
  const live = useContext(LiveContext)
  if (!live) throw new Error('no Live: the page is put together in app/')
  return live
}

/** Whether the stream is connected, and its last change. */
export function useConnection(): Connection {
  const live = useLiveContext()
  return useSyncExternalStore(live.subscribe, () => live.connection)
}

/** Why something the page shows could not be read again; undefined when all of it was. */
export function useFailure(): unknown {
  const live = useLiveContext()
  return useSyncExternalStore(live.subscribe, () => live.failure)
}

export interface LiveRead<T> {
  /** What the last read gave, for this key; undefined before the first. */
  data: T | undefined
  /** The last read's failure, when it has no answer to show instead: with `data` there is none. */
  error: unknown
  /** Read again now (the "try again" of a failed read). */
  retry(): void
}

/**
 * The read `read` for the view named `key` (null: no view), of `kinds`. A new key is a new view:
 * what the old one showed is not shown for it. `whileHidden`: read in a hidden tab too while it
 * says so (page.md 14.3's one exception).
 */
export function useLive<T>(key: string | null, kinds: readonly Kind[], read: (life: Life) => Promise<T>, whileHidden?: () => boolean): LiveRead<T> {
  const live = useLiveContext()
  const [state, setState] = useState<{ key: string | null; data?: T; error?: unknown }>({ key: null })
  const reader = useRef<Reader | null>(null)
  /** The key an answer is shown for. */
  const shown = useRef<string | null>(null)
  const latest = useRef(read)
  latest.current = read
  // Fixed for the view's life: whether it may read hidden is the view's kind, not a moment's.
  const hiddenToo = useRef(whileHidden)
  const kindsKey = kinds.join(',')
  useEffect(() => {
    if (key === null) return
    let alive = true
    const r = live.open({
      kinds: kindsKey === '' ? [] : (kindsKey.split(',') as Kind[]),
      whileHidden: hiddenToo.current,
      read: async life => {
        try {
          const data = await latest.current(life)
          if (!alive) return
          shown.current = key
          setState({ key, data })
        } catch (e) {
          // Stopped: the view closed or hid; what it shows stays, and `Live` owes it a read.
          if (e instanceof Stopped) throw e
          if (!alive || e instanceof SignedOut) return
          const stays = shown.current === key && !isNotHere(e)
          if (!stays) {
            shown.current = null
            setState({ key, error: e })
          }
          // With no answer it is owed; one that failed under what stays is the strip's to say.
          if (stays || e instanceof Unreachable) throw e
        }
      },
    })
    reader.current = r
    return () => {
      alive = false
      live.closeView(r)
      reader.current = null
    }
  }, [live, key, kindsKey])
  const retry = useCallback(() => reader.current?.poke(), [])
  const mine = state.key === key
  return { data: mine ? state.data : undefined, error: mine ? state.error : undefined, retry }
}
