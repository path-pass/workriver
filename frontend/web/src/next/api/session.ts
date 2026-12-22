// The page keeps the session on this origin and sets its own Authorization header.
import { recall } from '@/lib/storage'
import { BUILD, BUILD_HEADER, STOP, type Stop } from './build'
import type { PasswordLogin } from './wire'

export const TOKEN_KEY = 'workriver.session'

export interface Deps {
  readonly storage: Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>
  readonly fetch: typeof fetch
}

export type Failure = 'refused' | 'unavailable' | 'unreachable' | 'storage'

/** Send once. A new build stops this page but the next one can use the session. */
export async function signIn(d: Deps, input: PasswordLogin, b: { build: string; stop: Stop } = { build: BUILD, stop: STOP }): Promise<'signedIn' | 'stopped' | Failure> {
  if (b.stop.stopped) return 'stopped'
  let r: Response
  try {
    r = await d.fetch('/api/sign-in', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify(input),
      credentials: 'omit',
    })
  } catch {
    return 'unreachable'
  }
  const stopped = b.stop.met(b.build, r.headers.get(BUILD_HEADER))
  if (!r.ok) return stopped ? 'stopped' : r.status === 401 ? 'refused' : 'unavailable'
  const answer = await r.json().catch(() => null)
  if (!answer?.token || typeof answer.token !== 'string') return stopped ? 'stopped' : 'unavailable'
  try {
    d.storage.setItem(TOKEN_KEY, answer.token)
  } catch {
    return stopped ? 'stopped' : 'storage'
  }
  return stopped ? 'stopped' : 'signedIn'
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
