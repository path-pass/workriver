// The page's session (docs/design/next/page.md 21.2 rule 2 point 4). `workriver open` gives
// the page's address with a one-time code in its fragment, which a browser never sends; the
// shell takes it out of the address at once, posts it, and keeps the session's token the
// answer's body carries in this origin's storage. Every request to /api sends it as
// `Authorization: Bearer`; nothing is a cookie, and no address carries a credential.
import { recall } from '@/lib/storage'
import { BUILD, BUILD_HEADER, STOP, type Stop } from './build'

/** Where the session's token is kept: this origin's own storage. */
export const TOKEN_KEY = 'workriver.session'

/**
 * How long a code is good for, in seconds: the daemon's `CODE_LIFE`
 * (crates/workriver/src/http/session.rs; session.test.ts holds the two together). The sign-in
 * page says it from here.
 */
export const CODE_LIFE_S = 60

/** Whether the fragment is a sign-in fragment (`#code=…`), with a code or not. */
export function isSignIn(hash: string): boolean {
  return hash.startsWith('#code=')
}

/** The one-time code in a fragment `#code=<64 hex>`, if there is one. */
export function codeIn(hash: string): string | null {
  const m = /^#code=([0-9a-f]{64})$/.exec(hash)
  return m ? m[1] : null
}

export interface Place {
  readonly hash: string
  readonly pathname: string
  readonly search: string
}

export interface Deps {
  readonly location: Place
  /** Replaces the address without the fragment (history.replaceState). */
  readonly replace: (url: string) => void
  readonly storage: Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>
  readonly fetch: typeof fetch
}

/**
 * Takes a sign-in fragment out of the address, before anything else is done with it, and gives
 * its code (none when it holds none). Any other fragment, such as a message's anchor, stays. A
 * stopped page (build.ts) takes none: the code stays in the address, for the reload to exchange.
 */
export function takeCode(d: Deps, b: Builds = { build: BUILD, stop: STOP }): string | null {
  const hash = d.location.hash
  if (b.stop.stopped || !isSignIn(hash)) return null
  d.replace(d.location.pathname + d.location.search)
  return codeIn(hash)
}

/** What an exchange of a code came to; `stopped`: the service is another build (build.ts). */
export type Exchange = { token: string } | { refused: true } | { unreachable: true } | { stopped: true }

/** The page's build and its stop (build.ts). */
export interface Builds {
  readonly build: string
  readonly stop: Stop
}

/**
 * Posts a code for a session; its token is kept in this origin's storage. An answer of another
 * build stops the page (build.ts) and is acted on in one way only: a token it carries is kept,
 * for the code was spent and the document the user loads next signs in with it. A page already
 * stopped posts nothing.
 */
export async function exchange(d: Deps, code: string, b: Builds = { build: BUILD, stop: STOP }): Promise<Exchange> {
  if (b.stop.stopped) return { stopped: true }
  let r: Response
  try {
    r = await d.fetch('/api/sign-in', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ code }),
      credentials: 'omit',
    })
  } catch {
    return { unreachable: true }
  }
  const other = b.stop.met(b.build, r.headers.get(BUILD_HEADER))
  if (!r.ok) return other ? { stopped: true } : r.status >= 500 ? { unreachable: true } : { refused: true }
  try {
    const { token } = (await r.json()) as { token: unknown }
    if (typeof token !== 'string') return other ? { stopped: true } : { unreachable: true }
    d.storage.setItem(TOKEN_KEY, token)
    return other ? { stopped: true } : { token }
  } catch {
    return other ? { stopped: true } : { unreachable: true }
  }
}

/**
 * How the page starts: with a session, with none (the sign-in page), or with an exchange that
 * failed (the sign-in page, with the reason; a code that got no answer is held for a retry,
 * never put back in the address).
 */
export type Start = { kind: 'session'; token: string } | { kind: 'none' } | { kind: 'failed'; why: 'refused' | 'unreachable'; code: string | null } | { kind: 'stopped' }

/**
 * The session's token: the one a code in the address is exchanged for (a sign-in fragment is
 * taken out of the address first, whatever the exchange answers), else the one kept. The code
 * is added to `posted`, the codes this document has posted.
 */
export async function startSession(d: Deps, posted?: Set<string>, b?: Builds): Promise<Start> {
  const code = takeCode(d, b)
  if (code) {
    posted?.add(code)
    const x = await exchange(d, code, b)
    if ('stopped' in x) return { kind: 'stopped' }
    if ('token' in x) return { kind: 'session', token: x.token }
    if ('unreachable' in x) return { kind: 'failed', why: 'unreachable', code }
    const kept = d.storage.getItem(TOKEN_KEY)
    return kept ? { kind: 'session', token: kept } : { kind: 'failed', why: 'refused', code: null }
  }
  const kept = d.storage.getItem(TOKEN_KEY)
  return kept ? { kind: 'session', token: kept } : { kind: 'none' }
}

/** A request to the API with the session's header, and the token it carried (null: none). */
export async function api(d: Deps, path: string, init: RequestInit = {}): Promise<{ r: Response; sent: string | null }> {
  const sent = d.storage.getItem(TOKEN_KEY)
  const headers = new Headers(init.headers)
  if (sent) headers.set('authorization', `Bearer ${sent}`)
  const r = await d.fetch(path, { ...init, headers, credentials: 'omit' })
  return { r, sent }
}

/**
 * "Not authenticated" for the token `sent`: the session is dropped only when it is still the
 * one kept. A newer one (another tab signed in meanwhile) is left as it is. Whether it dropped.
 */
export function dropSession(d: Pick<Deps, 'storage'>, sent: string | null): boolean {
  if (d.storage.getItem(TOKEN_KEY) !== sent) return false
  d.storage.removeItem(TOKEN_KEY)
  return true
}

/** The browser's own dependencies; storage that cannot be read reads as nothing kept. */
export function browser(): Deps {
  return {
    location: window.location,
    replace: url => window.history.replaceState(null, '', url),
    storage: {
      getItem: recall,
      setItem: (k, v) => window.localStorage.setItem(k, v),
      removeItem: k => {
        try {
          window.localStorage.removeItem(k)
        } catch {
          /* nothing kept to remove */
        }
      },
    },
    fetch: (input, init) => window.fetch(input, init),
  }
}
