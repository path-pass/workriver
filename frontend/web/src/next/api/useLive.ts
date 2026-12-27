// A view's read, kept live by `Live` (live.ts): read when the view opens, again on a notice of a
// kind it reads or when the stream connects again, never two at once, never while hidden.
//
// - **A view shows the answer to its latest read**, and nothing arrives after it closed: an
//   answer for a key that is no longer the view's is dropped.
// - What it showed stays while it reads again, and while the service cannot be reached (the
//   connection's strip says why it is not new); a read without an answer is made again (live.ts).
// - **A read the service answered with a refusal (missing, not the reader's, a fault)
//   replaces what was shown**: the view draws its frame (section 11), never stale content and
//   its stale actions.
import { createContext, useCallback, useContext, useEffect, useRef, useState, useSyncExternalStore } from 'react'
import { SignedOut, Unreachable } from './client'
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

/** No answer to a part of a read: what is shown is `got`, and the read is owed as after any without an answer. */
export class Partly extends Unreachable {
  constructor(readonly got: unknown) { super('a part of the read had no answer') }
}

export interface LiveRead<T> {
  /** What the last read gave, for this key; undefined before the first. */
  data: T | undefined
  /** The last read's failure, when it has no answer to show instead. */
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
          if (alive) setState({ key, data })
        } catch (e) {
          // Stopped: the view closed or hid; what it shows stays, and `Live` owes it a read.
          if (e instanceof Stopped) throw e
          if (!alive || e instanceof SignedOut) return
          // Offline, what was shown stays; a refusal replaces it with its frame.
          if (e instanceof Partly) setState({ key, data: e.got as T })
          else setState(s => (s.key === key && s.data !== undefined && e instanceof Unreachable ? s : { key, error: e }))
          if (e instanceof Unreachable) throw e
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
