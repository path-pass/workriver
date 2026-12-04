// The page's session (docs/design/next/page.md 21.2 rule 2 point 4). `workriver open` gives
// the page's address with a one-time code in its fragment, which a browser never sends; the
// shell takes it out of the address at once, posts it, and keeps the session's token the
// answer's body carries in this origin's storage. Every request to /api sends it as
// `Authorization: Bearer`; nothing is a cookie, and no address carries a credential.

/** Where the session's token is kept: this origin's own storage. */
export const TOKEN_KEY = 'workriver.session'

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
 * The session's token: the one a code in the address is exchanged for (a sign-in fragment is
 * taken out of the address first, whatever the exchange answers; any other fragment, such as
 * a message's anchor, stays), else the one kept. None when there is neither, or the exchange
 * is refused: the page then shows its sign-in page.
 */
export async function startSession(d: Deps): Promise<string | null> {
  const code = codeIn(d.location.hash)
  if (isSignIn(d.location.hash)) d.replace(d.location.pathname + d.location.search)
  if (code) {
    const r = await d.fetch('/api/sign-in', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ code }),
      credentials: 'omit',
    })
    if (r.ok) {
      const { token } = (await r.json()) as { token: string }
      d.storage.setItem(TOKEN_KEY, token)
      return token
    }
  }
  return d.storage.getItem(TOKEN_KEY)
}

/** A request to the API with the session's header; a "not authenticated" answer drops it. */
export async function api(d: Deps, path: string, init: RequestInit = {}): Promise<Response> {
  const token = d.storage.getItem(TOKEN_KEY)
  const headers = new Headers(init.headers)
  if (token) headers.set('authorization', `Bearer ${token}`)
  const r = await d.fetch(path, { ...init, headers, credentials: 'omit' })
  if (r.status === 401) d.storage.removeItem(TOKEN_KEY)
  return r
}

/** The browser's own dependencies. */
export function browser(): Deps {
  return {
    location: window.location,
    replace: url => window.history.replaceState(null, '', url),
    storage: window.localStorage,
    fetch: (input, init) => window.fetch(input, init),
  }
}
