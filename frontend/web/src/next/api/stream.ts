// The one push channel (page.md 21.2): `GET /api/changes`, server-sent events read by `fetch`
// with the session's header (the browser's EventSource cannot send one), parsed by
// eventsource-parser. Its first event names the stream; each later one is a notice: the kinds of
// records that changed, and nothing of where (services.md 4.3, U21). It carries no content.
//
// It has no position, so every connection is a new subscription: the page reads every open
// view again on each first event (live.ts). When it ends or fails it is tried again, after a
// pause that grows to a few seconds.
//
// A connection can die with nothing to tell the browser (page.md 11). So `SILENT_MS` without a
// byte, the service's keepalive among them, ends it as lost, and a try that gets none too: the
// one timer of a page that is connected and idle, set anew by each byte. What else waits for an
// answer is ended with it (`Handlers.silent`), and what is asked from then on waits until the
// next try has found a connection that works (`fresh`, `Handlers.works`).
//
// The build is compared before anything of an answer is acted on (build.ts): the response's
// header, before a 401 drops the session, and the first event's. Another build stops the page,
// and with it the stream, which is not tried again. A notice counts only after a first event
// that reads as one; a first event that does not ends the connection, which is tried again.
import { createParser } from 'eventsource-parser'
import { BUILD, BUILD_HEADER, STOP, type Stop } from './build'
import { browser, TOKEN_KEY } from './session'
import type { Notice, Opened } from './wire'

/** The owners whose notices the stream carries. */
export type Kind = 'work' | 'merges' | 'agents' | 'chat' | 'deliveries' | 'inputs' | 'projects' | 'output' | 'code'

/** A notice: which kinds of records changed. */
export type { Notice }

/** A notice as the stream sends it, or null for bytes that are none. */
export function parseNotice(data: string): Notice | null {
  try {
    const n = JSON.parse(data) as Partial<Notice>
    return Array.isArray(n.kinds) ? { kinds: n.kinds } : null
  } catch {
    return null
  }
}

export interface Handlers {
  first(f: Opened): void
  notice(n: Notice): void
  /** The connection ended or could not be made; it is tried again. */
  lost(): void
  /** Nothing came for `SILENT_MS`, or no connection works yet since: any there is may be dead. */
  silent(): void
  /** A connection works again since `silent`. */
  works(): void
  /** The session was refused: no retry. */
  signedOut(): void
}

export interface StreamDeps {
  readonly fetch: typeof fetch
  readonly storage: Pick<Storage, 'getItem' | 'removeItem'>
  readonly setTimeout: (f: () => void, ms: number) => unknown
  readonly clearTimeout: (t: unknown) => void
  /** This page's build (build.ts). */
  readonly build: string
  /** The page's stop on another build (build.ts). */
  readonly stop: Stop
}

/** The pauses before trying again, one after another; the last repeats. */
export const RETRY_MS = [250, 1000, 2000, 5000] as const

/** How long without a byte until the connection is lost: more than two of the service's keepalives, one every 15 s. */
export const SILENT_MS = 40_000

/** How many connections a browser keeps to one origin, of each kind: with credentials (pages, modules) and without (the API). */
const CONNECTIONS = 6

/** A first event as the service sends it, or null for one that reads as none. */
export function parseOpened(data: string): Opened | null {
  try {
    const o = JSON.parse(data) as Partial<Opened> | null
    return o !== null && typeof o === 'object' && typeof o.stream === 'string' && typeof o.build === 'string' ? { stream: o.stream, build: o.build } : null
  } catch {
    return null
  }
}

/** Connects and stays connected until the returned function is called, or the page stops. */
export function connect(d: StreamDeps, h: Handlers): () => void {
  let stopped = false
  let tries = 0
  let timer: unknown = null
  /** The connection being made or held. */
  let abort: AbortController | null = null
  /** Since a silence: the browser may still hold idle connections that died then, and would use them. */
  let stale = false
  const end = () => {
    stopped = true
    if (timer !== null) d.clearTimeout(timer)
    timer = null
    abort?.abort()
  }
  const unsubscribe = d.stop.subscribe(end)

  const again = () => {
    if (stopped) return
    const ms = RETRY_MS[Math.min(tries, RETRY_MS.length - 1)]
    tries += 1
    timer = d.setTimeout(() => {
      timer = null
      void run()
    }, ms)
  }

  /**
   * Asks on as many connections as the browser keeps, of both kinds: the sign-in page and a module
   * are to arrive too. The first answer ends the other requests, and each dead connection with its
   * own. The build is compared first (wire.md 3).
   */
  async function fresh(headers: HeadersInit, signal: AbortSignal) {
    const all = new AbortController()
    signal.addEventListener('abort', () => all.abort())
    const ask = async (credentials: RequestCredentials) => {
      const r = await d.fetch('/api/session', { headers, credentials, cache: 'no-store', signal: all.signal })
      d.stop.met(d.build, r.headers.get(BUILD_HEADER))
    }
    await Promise.any(Array.from({ length: CONNECTIONS }, () => [ask('omit'), ask('same-origin')]).flat())
    all.abort()
    if (d.stop.stopped) return
    stale = false
    h.works()
  }

  async function run() {
    if (stopped || d.stop.stopped) return
    const token = d.storage.getItem(TOKEN_KEY)
    if (!token) {
      h.signedOut()
      return
    }
    const mine = new AbortController()
    abort = mine
    let silence: unknown = null
    /** A sign of the service, whatever it is; the first is waited for as long. */
    const heard = () => {
      if (silence !== null) d.clearTimeout(silence)
      silence = d.setTimeout(() => {
        stale = true
        mine.abort()
      }, SILENT_MS)
    }
    heard()
    const authorization = `Bearer ${token}`
    try {
      if (stale) await fresh({ authorization }, mine.signal)
      if (d.stop.stopped) return
      const r = await d.fetch('/api/changes', { headers: { authorization, accept: 'text/event-stream' }, credentials: 'omit', signal: mine.signal })
      if (d.stop.met(d.build, r.headers.get(BUILD_HEADER))) return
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
      let opened = false
      const parser = createParser({
        onEvent(e) {
          if (stopped || mine.signal.aborted) return
          if (e.event === 'stream') {
            const first = parseOpened(e.data)
            // Not a first event: this connection ends, and is tried again.
            if (first === null) return mine.abort()
            if (d.stop.met(d.build, first.build)) return
            tries = 0
            opened = true
            h.first(first)
          } else if (e.event === 'change' && opened) {
            const n = parseNotice(e.data)
            if (n) h.notice(n)
          }
        },
      })
      const reader = r.body.pipeThrough(new TextDecoderStream()).getReader()
      for (;;) {
        const { value, done } = await reader.read()
        if (done) break
        heard()
        parser.feed(value)
      }
    } catch {
      /* lost below */
    } finally {
      d.clearTimeout(silence)
    }
    if (stopped) return
    h.lost()
    if (stale) h.silent()
    again()
  }

  void run()
  return () => {
    unsubscribe()
    end()
  }
}

/** The browser's own dependencies. */
export function browserStream(): StreamDeps {
  return {
    fetch: (input, init) => window.fetch(input, init),
    storage: browser().storage,
    setTimeout: (f, ms) => window.setTimeout(f, ms),
    clearTimeout: t => window.clearTimeout(t as number),
    build: BUILD,
    stop: STOP,
  }
}
