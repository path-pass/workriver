// The one push channel (page.md 21.2): `GET /api/changes`, server-sent events read by `fetch`
// with the session's header (the browser's EventSource cannot send one), parsed by
// eventsource-parser. Its first event names the stream; each later one is a notice: the kinds of
// records that changed, and nothing of where (services.md 4.3, U21). It carries no content.
//
// It has no position, so every connection is a new subscription: the page reads every open
// view again on each first event (live.ts). When it ends or fails it is tried again, after a
// pause that grows to a few seconds; that timer runs only while there is no connection, so a
// page that is connected and idle runs none.
import { createParser } from 'eventsource-parser'
import { browser, TOKEN_KEY } from './session'

/** The owners whose notices the stream carries. */
export type Kind = 'work' | 'merges' | 'agents' | 'chat' | 'deliveries' | 'inputs' | 'projects' | 'output'

/** A notice: which kinds of records changed. */
export interface Notice {
  kinds: string[]
}

/** A notice as the stream sends it, or null for bytes that are none. */
export function parseNotice(data: string): Notice | null {
  try {
    const n = JSON.parse(data) as Partial<Notice>
    return Array.isArray(n.kinds) ? { kinds: n.kinds } : null
  } catch {
    return null
  }
}

/** The stream's first event: its name. */
export interface First {
  stream: string
}

export interface Handlers {
  first(f: First): void
  notice(n: Notice): void
  /** The connection ended or could not be made; it is tried again. */
  lost(): void
  /** The session was refused: no retry. */
  signedOut(): void
}

export interface StreamDeps {
  readonly fetch: typeof fetch
  readonly storage: Pick<Storage, 'getItem' | 'removeItem'>
  readonly setTimeout: (f: () => void, ms: number) => unknown
  readonly clearTimeout: (t: unknown) => void
}

/** The pauses before trying again, one after another; the last repeats. */
export const RETRY_MS = [250, 1000, 2000, 5000] as const

/** Connects and stays connected until the returned function is called. */
export function connect(d: StreamDeps, h: Handlers): () => void {
  let stopped = false
  let tries = 0
  let timer: unknown = null
  const abort = new AbortController()

  const again = () => {
    if (stopped) return
    const ms = RETRY_MS[Math.min(tries, RETRY_MS.length - 1)]
    tries += 1
    timer = d.setTimeout(() => {
      timer = null
      void run()
    }, ms)
  }

  async function run() {
    const token = d.storage.getItem(TOKEN_KEY)
    if (!token) {
      h.signedOut()
      return
    }
    try {
      const r = await d.fetch('/api/changes', { headers: { authorization: `Bearer ${token}`, accept: 'text/event-stream' }, credentials: 'omit', signal: abort.signal })
      if (r.status === 401) {
        // Only the session it was sent with ends; a newer one kept meanwhile is connected now.
        if (d.storage.getItem(TOKEN_KEY) !== token) {
          tries = 0
          void run()
          return
        }
        d.storage.removeItem(TOKEN_KEY)
        h.signedOut()
        return
      }
      if (!r.ok || !r.body) throw new Error(`the change stream answered ${r.status}`)
      const parser = createParser({
        onEvent(e) {
          if (e.event === 'stream') {
            try {
              tries = 0
              h.first(JSON.parse(e.data) as First)
            } catch {
              /* not a first event: the connection is dropped below when it ends */
            }
          } else if (e.event === 'change') {
            const n = parseNotice(e.data)
            if (n) h.notice(n)
          }
        },
      })
      const reader = r.body.pipeThrough(new TextDecoderStream()).getReader()
      for (;;) {
        const { value, done } = await reader.read()
        if (done) break
        parser.feed(value)
      }
    } catch {
      /* lost below */
    }
    if (stopped) return
    h.lost()
    again()
  }

  void run()
  return () => {
    stopped = true
    if (timer !== null) d.clearTimeout(timer)
    abort.abort()
  }
}

/** The browser's own dependencies. */
export function browserStream(): StreamDeps {
  return {
    fetch: (input, init) => window.fetch(input, init),
    storage: browser().storage,
    setTimeout: (f, ms) => window.setTimeout(f, ms),
    clearTimeout: t => window.clearTimeout(t as number),
  }
}
