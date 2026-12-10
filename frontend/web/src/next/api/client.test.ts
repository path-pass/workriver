import { describe, expect, it } from 'vitest'
import { client, SessionMoved, SignedOut, type Deps } from './client'
import { TOKEN_KEY } from './session'
import { connect, type StreamDeps } from './stream'

const tick = () => new Promise(r => setTimeout(r, 0))

/** A client whose requests wait until the test answers them, each by the token it carried. */
function rig(first: string | null) {
  const store = new Map<string, string>()
  if (first) store.set(TOKEN_KEY, first)
  const nav: string[] = []
  const sent: { path: string; method: string; token: string | null }[] = []
  const waiting: ((r: Response) => void)[] = []
  const d: Deps = {
    location: { hash: '', pathname: '/', search: '' },
    replace: () => {},
    storage: { getItem: k => store.get(k) ?? null, setItem: (k, v) => void store.set(k, v), removeItem: k => void store.delete(k) },
    navigate: p => void nav.push(p),
    fetch: (input, init) => {
      const token = new Headers(init?.headers).get('authorization')?.replace('Bearer ', '') ?? null
      sent.push({ path: String(input), method: init?.method ?? 'GET', token })
      return new Promise<Response>(ok => waiting.push(ok))
    },
  }
  const answer = (r: Response) => waiting.shift()!(r)
  return { c: client(d), store, nav, sent, answer }
}

const json = (status: number, body: unknown) => new Response(JSON.stringify(body), { status })

describe('a 401 acts only on the session it was sent with (page.md 21.2 rule 2)', () => {
  it('a late 401 of an older session leaves the newer one, and a read goes on under it', async () => {
    const t = rig('old fixture')
    const read = t.c.get<{ ok: boolean }>('/api/projects')
    t.store.set(TOKEN_KEY, 'new fixture')
    t.answer(json(401, {}))
    await tick()
    expect(t.store.get(TOKEN_KEY)).toBe('new fixture')
    expect(t.nav).toEqual([])
    // The read is asked again, once, with the session there is now.
    expect(t.sent.map(s => s.token)).toEqual(['old fixture', 'new fixture'])
    t.answer(json(200, { ok: true }))
    expect(await read).toEqual({ ok: true })
  })

  it('a late 401 of an older session does not send a write again', async () => {
    const t = rig('old fixture')
    const write = t.c.post('/api/intents/i/done', {})
    t.store.set(TOKEN_KEY, 'new fixture')
    t.answer(json(401, {}))
    await expect(write).rejects.toBeInstanceOf(SessionMoved)
    expect(t.sent).toHaveLength(1)
    expect(t.store.get(TOKEN_KEY)).toBe('new fixture')
    expect(t.nav).toEqual([])
  })

  it('a 401 of the session there is drops it and goes to the sign-in path', async () => {
    const t = rig('only fixture')
    const read = t.c.get('/api/projects')
    t.answer(json(401, {}))
    await expect(read).rejects.toBeInstanceOf(SignedOut)
    expect(t.store.has(TOKEN_KEY)).toBe(false)
    expect(t.nav).toEqual(['/sign-in'])
  })

  it('the change stream: a late 401 of an older session connects again under the newer one', async () => {
    const store = new Map<string, string>([[TOKEN_KEY, 'old fixture']])
    const tokens: string[] = []
    const waiting: ((r: Response) => void)[] = []
    let signedOut = 0
    const d: StreamDeps = {
      storage: { getItem: k => store.get(k) ?? null, removeItem: k => void store.delete(k) },
      fetch: (_input, init) => {
        tokens.push(new Headers(init?.headers).get('authorization')!.replace('Bearer ', ''))
        return new Promise<Response>(ok => waiting.push(ok))
      },
      setTimeout: f => setTimeout(f, 0),
      clearTimeout: t => clearTimeout(t as ReturnType<typeof setTimeout>),
    }
    const stop = connect(d, { first: () => {}, notice: () => {}, lost: () => {}, signedOut: () => void (signedOut += 1) })
    store.set(TOKEN_KEY, 'new fixture')
    waiting.shift()!(new Response('', { status: 401 }))
    await tick()
    await tick()
    expect(signedOut).toBe(0)
    expect(store.get(TOKEN_KEY)).toBe('new fixture')
    expect(tokens).toEqual(['old fixture', 'new fixture'])
    stop()
  })
})

describe('bytes and a multipart post carry the session as every request does', () => {
  it('a file is read as bytes with the token', async () => {
    const t = rig('fixture token')
    const got = t.c.bytes('/api/attachments/f1')
    t.answer(new Response(new Uint8Array([1, 2, 3]), { status: 200 }))
    expect(new Uint8Array(await got)).toEqual(new Uint8Array([1, 2, 3]))
    expect(t.sent).toEqual([{ path: '/api/attachments/f1', method: 'GET', token: 'fixture token' }])
  })

  it('a refused read of bytes is the refusal', async () => {
    const t = rig('fixture token')
    const got = t.c.bytes('/api/attachments/f1')
    t.answer(json(404, { refused: { kind: 'not_here', code: 'files.not_here', params: {}, message: 'no' } }))
    await expect(got).rejects.toMatchObject({ status: 404, refusal: { code: 'files.not_here' } })
  })

  it('a multipart post is a POST with the token and the form as its body', async () => {
    const t = rig('fixture token')
    const form = new FormData()
    form.append('post', '{}')
    const sent = t.c.postForm('/api/chat/post', form)
    t.answer(json(200, { message: { id: 'm' } }))
    expect(await sent).toEqual({ message: { id: 'm' } })
    expect(t.sent).toEqual([{ path: '/api/chat/post', method: 'POST', token: 'fixture token' }])
  })
})
