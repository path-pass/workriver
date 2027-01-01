import { expect, it } from 'vitest'
import { Stop } from './build'
import { signIn, TOKEN_KEY, type Deps } from './session'

const credentials = { name: ' É ', password: ' synthetic phrase ' }

function rig(answer: Response | null) {
  const store = new Map<string, string>()
  const posted: Request[] = []
  const d: Deps = {
    storage: { getItem: k => store.get(k) ?? null, setItem: (k, v) => void store.set(k, v), removeItem: k => void store.delete(k) },
    fetch: async (path, init) => {
      posted.push(new Request(new URL(String(path), 'http://localhost'), init))
      if (!answer) throw new Error('offline')
      return answer
    },
  }
  return { d, store, posted }
}

it('posts the exact credentials in one JSON body and stores only the session', async () => {
  const { d, posted, store } = rig(Response.json({ token: 'T' }))
  expect(await signIn(d, credentials)).toBe('signedIn')
  expect(posted).toHaveLength(1)
  const [request] = posted
  expect(request!.url).toBe('http://localhost/api/sign-in')
  expect(request!.method).toBe('POST')
  expect(request!.credentials).toBe('omit')
  expect(request!.headers.get('authorization')).toBeNull()
  expect(request!.headers.get('content-type')).toBe('application/json')
  expect(await request!.json()).toEqual(credentials)
  expect([...store]).toEqual([[TOKEN_KEY, 'T']])
})

it('never replays the password or discards a newer session on failure', async () => {
  for (const [status, expected] of [[401, 'refused'], [503, 'unavailable'], [500, 'unavailable'], [200, 'unavailable'], [0, 'unreachable']] as const) {
    const { d, posted, store } = rig(status ? Response.json({}, { status }) : null)
    store.set(TOKEN_KEY, 'newer')
    expect(await signIn(d, credentials)).toBe(expected)
    expect(posted).toHaveLength(1)
    expect([...store]).toEqual([[TOKEN_KEY, 'newer']])
  }
})

it('reports a storage failure and sends nothing after a build stop', async () => {
  const { d, posted } = rig(Response.json({ token: 'T' }))
  d.storage.setItem = () => { throw new Error('no storage') }
  expect(await signIn(d, credentials)).toBe('storage')
  const stop = new Stop()
  stop.stop()
  expect(await signIn(d, credentials, { build: 'b1', stop })).toBe('stopped')
  expect(posted).toHaveLength(1)
})
