/// <reference types="node" />
import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { Stop } from './build'
import { CODE_LIFE_S, codeIn, exchange, startSession, takeCode, TOKEN_KEY, type Deps } from './session'

const code = 'a'.repeat(64)

function deps(hash: string, answer: Response | null): { d: Deps; replaced: string[]; store: Map<string, string>; posted: unknown[] } {
  const replaced: string[] = []
  const store = new Map<string, string>()
  const posted: unknown[] = []
  const d: Deps = {
    location: { hash, pathname: '/projects', search: '?x=1' },
    replace: url => replaced.push(url),
    storage: { getItem: k => store.get(k) ?? null, setItem: (k, v) => void store.set(k, v), removeItem: k => void store.delete(k) },
    fetch: async (input, init) => {
      posted.push({ input, body: init?.body, credentials: init?.credentials })
      if (!answer) throw new Error('no request was expected')
      return answer
    },
  }
  return { d, replaced, store, posted }
}

describe('the sign-in exchange', () => {
  it('reads only a fragment of one code', () => {
    expect(codeIn(`#code=${code}`)).toBe(code)
    expect(codeIn(`#code=${code}x`)).toBeNull()
    expect(codeIn('#code=abc')).toBeNull()
    expect(codeIn('')).toBeNull()
  })

  it('takes the code out of the address, posts it in the body and keeps the token', async () => {
    const t = deps(`#code=${code}`, new Response(JSON.stringify({ token: 'T' }), { status: 200 }))
    expect(await startSession(t.d)).toEqual({ kind: 'session', token: 'T' })
    expect(t.replaced).toEqual(['/projects?x=1'])
    expect(t.posted).toEqual([{ input: '/api/sign-in', body: JSON.stringify({ code }), credentials: 'omit' }])
    expect(t.store.get(TOKEN_KEY)).toBe('T')
  })

  it('a refused code leaves no token and the address without it, and says it was refused', async () => {
    const t = deps(`#code=${code}`, new Response('{}', { status: 401 }))
    expect(await startSession(t.d)).toEqual({ kind: 'failed', why: 'refused', code: null })
    expect(t.replaced).toEqual(['/projects?x=1'])
  })

  it('an exchange that gets no answer keeps the code for a retry, out of the address', async () => {
    const t = deps(`#code=${code}`, null)
    expect(await startSession(t.d)).toEqual({ kind: 'failed', why: 'unreachable', code })
    expect(t.replaced).toEqual(['/projects?x=1'])
    expect(t.store.has(TOKEN_KEY)).toBe(false)
  })

  it("says the code's real life: the daemon's, from one place", () => {
    const rust = readFileSync('../../crates/workriver/src/http/session.rs', 'utf8')
    const m = /pub const CODE_LIFE: Duration = Duration::from_secs\((\d+)\);/.exec(rust)
    expect(m).not.toBeNull()
    expect(CODE_LIFE_S).toBe(Number(m![1]))
  })

  it('keeps an ordinary anchor: only a sign-in fragment is taken out', async () => {
    const t = deps('#m-0193a000-0000-7000-8000-00000000000a', null)
    t.store.set(TOKEN_KEY, 'K')
    expect(await startSession(t.d)).toEqual({ kind: 'session', token: 'K' })
    expect(t.replaced).toEqual([])
    expect(t.posted).toEqual([])
  })

  it('takes out a sign-in fragment that holds no code too', async () => {
    const t = deps('#code=not-one', null)
    expect(await startSession(t.d)).toEqual({ kind: 'none' })
    expect(t.replaced).toEqual(['/projects?x=1'])
    expect(t.posted).toEqual([])
  })

  it('a stopped page sends no sign-in: a new code stays in the address, for the reload to exchange (wire.md 3)', async () => {
    const t = deps(`#code=${code}`, new Response(JSON.stringify({ token: 'T' }), { status: 200 }))
    const stop = new Stop()
    stop.stop()
    const b = { build: 'b1', stop }
    // A code that came to the document after it stopped (main.tsx's `fresh`): not taken, not posted.
    expect(takeCode(t.d, b)).toBeNull()
    expect(await exchange(t.d, code, b)).toEqual({ stopped: true })
    expect(t.replaced).toEqual([])
    expect(t.posted).toEqual([])
    expect(t.store.has(TOKEN_KEY)).toBe(false)
    // The reload is a new document, not stopped: it takes the code and exchanges it.
    expect(await startSession(t.d, undefined, { build: 'b1', stop: new Stop() })).toEqual({ kind: 'session', token: 'T' })
    expect(t.replaced).toEqual(['/projects?x=1'])
  })

  it('with no code, the kept token and no request', async () => {
    const t = deps('', null)
    t.store.set(TOKEN_KEY, 'K')
    expect(await startSession(t.d)).toEqual({ kind: 'session', token: 'K' })
    expect(t.posted).toEqual([])
    expect(t.replaced).toEqual([])
  })
})
