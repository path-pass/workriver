// The only way to the service (page.md 21.2): every request to /api carries the session's
// token as `Authorization: Bearer` (session.ts), and its answer is read here in one shape.
//
// - A refusal is the API's one shape (`{refused: {kind, code, params, message}}`), thrown
//   as `Refused`; the page shows the dictionaries' text for its code, the service's sentence
//   when they have none.
// - "Not authenticated" drops the token (session.ts) and **navigates the top document to
//   `/sign-in`** of this origin: a real navigation, the one thing the page can cause in the
//   desktop client (client.md 3, the sign-in path). It carries nothing. **It acts only on the
//   session the request was sent with**: when another sign-in kept a newer one meanwhile, that
//   one stays, a read is asked again under it, and a write is not sent again (`SessionMoved`).
// - No answer at all (the service down, the connection lost, or silent: `silent`) is `Unreachable`.
// - A write that committed answers the row as read now, or, when that read failed, what was
//   written (`written`, `not_read`): never a failure after the commit.
// - An answer of another build than the page's stops the page (build.ts): it is handed to no
//   one, nor acted on (a 401 drops no session), and once stopped nothing more is sent.
import { BUILD, BUILD_HEADER, never, STOP, type Stop } from './build'
import type { RefusalBody, Refused as Refusal } from './wire'
import { api, browser, dropSession, type Deps as SessionDeps } from './session'

/** The path a refused session goes to. */
export const SIGN_IN = '/sign-in'

/** A refusal as the API answers it (`RefusalBody.refused`). */
export type { Refusal }

/** A request the service refused, with its status and its refusal. */
export class Refused extends Error {
  constructor(readonly status: number, readonly refusal: Refusal) {
    super(refusal.message)
  }
}

/** Whether a failure is "not here": the thing is missing, or the reader may not read it. */
export function isNotHere(e: unknown): boolean {
  return e instanceof Refused && (e.status === 404 || e.status === 403)
}

/** A request that got no answer: the service cannot be reached. */
export class Unreachable extends Error {}

/**
 * The requests of one read, together: it ends when all of them have (Promise.all ends at the
 * first failure, the others still on their way). A failure that is an answer, a refusal, is told
 * before one that is none.
 */
export async function together<T extends readonly unknown[]>(requests: readonly [...T]): Promise<{ -readonly [K in keyof T]: Awaited<T[K]> }> {
  const ends = await Promise.allSettled(requests)
  const failures = ends.flatMap(e => (e.status === 'rejected' ? [e.reason as unknown] : []))
  if (failures.length > 0) throw failures.find(e => !(e instanceof Unreachable)) ?? failures[0]
  return Promise.all(requests)
}

/** An answer without a field its route always sends: the service's fault, never filled in (wire.md 3). */
export class Broken extends Error {
  constructor(readonly field: string) {
    super(`the answer lacks ${field}`)
  }
}

/** The session was refused: the page is on its way to the sign-in page. */
export class SignedOut extends Error {}

/** A write sent with a session that another sign-in replaced meanwhile: not sent again. */
export class SessionMoved extends Error {}

/** A press the page knows to be stale: what it was on has moved on, and nothing was sent. */
export class Superseded extends Error {}

/** What a write answers: the row read after the commit, or that it was written. */
export type Receipt<T> = T | { written: Record<string, unknown>; not_read: RefusalBody }

export interface Deps extends SessionDeps {
  /** Loads another document in the top window (location.assign). */
  readonly navigate: (path: string) => void
  /** This page's build (build.ts). */
  readonly build: string
  /** The page's stop on another build (build.ts). */
  readonly stop: Stop
}

export interface Client {
  get<T>(path: string): Promise<T>
  /** A route's bytes, read with the session's header (never by opening the route). */
  bytes(path: string): Promise<ArrayBuffer>
  post<T>(path: string, body?: unknown): Promise<Receipt<T>>
  /** A post as `multipart/form-data` (its boundary set by the browser). */
  postForm<T>(path: string, form: FormData): Promise<Receipt<T>>
  /** Signs out: the session ends at the daemon, then in this origin's storage; then the sign-in path. */
  signOut(): Promise<void>
  /**
   * The connections there are may be dead (stream.ts): every request without its answer ends, as
   * `Unreachable`, and one made from now on is not sent before `works`, or ends at the next call.
   */
  silent(): void
  /** A connection works: what waited for one is sent. */
  works(): void
}

function refusalOf(status: number, body: unknown): Refusal {
  const r = (body as { refused?: Partial<Refusal> } | null)?.refused
  return {
    kind: r?.kind ?? 'broken',
    code: r?.code ?? `http.${status}`,
    params: r?.params ?? {},
    message: r?.message ?? `the service answered ${status}`,
  }
}

/** A client over `d`. */
export function client(d: Deps): Client {
  /** Ends the requests on their way. */
  let going = new AbortController()
  /** Since `silent`, until `works`: what a request made now waits for. */
  let waits: { works: Promise<void>; go: () => void; end: () => void } | null = null
  async function send(path: string, init: RequestInit) {
    if (waits) await waits.works
    if (d.stop.stopped) return never<Awaited<ReturnType<typeof api>>>()
    return api(d, path, { ...init, signal: going.signal })
  }
  async function request<T>(path: string, init: RequestInit, again = true, read: (r: Response) => Promise<unknown> = r => r.json()): Promise<T> {
    if (d.stop.stopped) return never()
    let answer: { r: Response; sent: string | null }
    try {
      answer = await send(path, init)
    } catch {
      if (d.stop.stopped) return never()
      throw new Unreachable(path)
    }
    const { r, sent } = answer
    if (d.stop.met(d.build, r.headers.get(BUILD_HEADER))) return never()
    if (r.status === 401) {
      if (dropSession(d, sent)) {
        d.navigate(SIGN_IN)
        throw new SignedOut(path)
      }
      // Another sign-in kept a newer session while this was on its way: a read goes on under
      // it, once; a write is never sent twice.
      if (init.method === 'GET' && again) return request<T>(path, init, false, read)
      throw new SessionMoved(path)
    }
    if (!r.ok) {
      const body = await r.json().catch(() => null)
      throw new Refused(r.status, refusalOf(r.status, body))
    }
    try {
      return (await read(r)) as T
    } catch {
      throw new Unreachable(path)
    }
  }
  return {
    get: path => request(path, { method: 'GET' }),
    bytes: path => request(path, { method: 'GET' }, true, r => r.arrayBuffer()),
    post: (path, body) =>
      request(path, body === undefined ? { method: 'POST' } : { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) }),
    postForm: (path, form) => request(path, { method: 'POST', body: form }),
    signOut: async () => {
      // A session that already ended is signed out too: the 401 has gone to the sign-in path.
      if (d.stop.stopped) return never()
      const { r, sent } = await send('/api/sign-out', { method: 'POST' }).catch(() => {
        throw new Unreachable('/api/sign-out')
      })
      if (d.stop.met(d.build, r.headers.get(BUILD_HEADER))) return never()
      if (!r.ok && r.status !== 401) throw new Refused(r.status, refusalOf(r.status, await r.json().catch(() => null)))
      dropSession(d, sent)
      d.navigate(SIGN_IN)
    },
    silent: () => {
      going.abort()
      going = new AbortController()
      waits?.end()
      let go!: () => void
      let end!: () => void
      const works = new Promise<void>((ok, no) => ([go, end] = [ok, no]))
      // Ended with nothing waiting, it is no failure.
      works.catch(() => {})
      waits = { works, go, end }
    },
    works: () => {
      waits?.go()
      waits = null
    },
  }
}

/** The browser's own dependencies, with the top document's navigation. */
export function browserDeps(): Deps {
  return { ...browser(), navigate: path => window.location.assign(path), build: BUILD, stop: STOP }
}

let shared: Client | null = null
/** The page's client. */
export function http(): Client {
  return (shared ??= client(browserDeps()))
}

/** Whether a write's answer says it was written but could not be read back. */
export function notRead<T>(r: Receipt<T>): r is { written: Record<string, unknown>; not_read: RefusalBody } {
  return typeof r === 'object' && r !== null && 'not_read' in r && 'written' in r
}

/** A write with its files (W32): its JSON in the part `part`, then one part per file. */
export function withFiles(part: string, body: unknown, files: readonly File[]): FormData {
  const form = new FormData()
  form.append(part, JSON.stringify(body))
  for (const f of files) form.append('file', f, f.name)
  return form
}
