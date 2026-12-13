import { describe, expect, it } from 'vitest'
import { client, SessionMoved, SignedOut, type Deps } from './client'
import { TOKEN_KEY } from './session'
import { connect, type StreamDeps } from './stream'

const tick = () => new Promise(r => setTimeout(r, 0))

/** A client whose requests wait until the test answers them, each by the token it carried. */
function rig(first: string | null, build = 'dev') {
  const store = new Map<string, string>()
  if (first) store.set(TOKEN_KEY, first)
  const nav: string[] = []
  const reloads: number[] = []
  const sent: { path: string; method: string; token: string | null }[] = []
  const waiting: ((r: Response) => void)[] = []
  const d: Deps = {
    location: { hash: '', pathname: '/', search: '' },
    replace: () => {},
    storage: { getItem: k => store.get(k) ?? null, setItem: (k, v) => void store.set(k, v), removeItem: k => void store.delete(k) },
    navigate: p => void nav.push(p),
    build,
    reload: () => void reloads.push(1),
    fetch: (input, init) => {
      const token = new Headers(init?.headers).get('authorization')?.replace('Bearer ', '') ?? null
      sent.push({ path: String(input), method: init?.method ?? 'GET', token })
      return new Promise<Response>(ok => waiting.push(ok))
    },
  }
  const answer = (r: Response) => waiting.shift()!(r)
  return { c: client(d), store, nav, sent, answer, reloads }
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
      build: 'dev',
      reload: () => {},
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

describe('one build (wire.md 3): an answer of another build loads the document again', () => {
  const of = (build: string | null, status = 200, body: unknown = { items: [] }) =>
    new Response(JSON.stringify(body), { status, headers: build === null ? {} : { 'x-workriver-build': build } })

  it('a built page that reads an answer of another build loads again and hands nothing on', async () => {
    for (const r of [of('b2'), of('b2', 404, { refused: { kind: 'not_here', code: 'x', params: {}, message: 'no' } }), of('b2', 401)]) {
      const t = rig('fixture token', 'b1')
      let settled = false
      void t.c.get('/api/projects').then(
        () => (settled = true),
        () => (settled = true),
      )
      t.answer(r)
      await tick()
      await tick()
      expect(t.reloads).toEqual([1])
      expect(settled).toBe(false)
      expect(t.nav).toEqual([])
      expect(t.store.get(TOKEN_KEY)).toBe('fixture token')
    }
  })

  it('an answer of its own build, or naming none, is handed on', async () => {
    for (const r of [of('b1'), of(null)]) {
      const t = rig('fixture token', 'b1')
      const read = t.c.get('/api/projects')
      t.answer(r)
      expect(await read).toEqual({ items: [] })
      expect(t.reloads).toEqual([])
    }
  })

  it('a page that is no build (dev) compares nothing', async () => {
    const t = rig('fixture token', 'dev')
    const read = t.c.get('/api/projects')
    t.answer(of('b2'))
    expect(await read).toEqual({ items: [] })
    expect(t.reloads).toEqual([])
  })

  /** The change stream of a page of `build`, whose first event names `theirs`. */
  async function streamOf(build: string, theirs: string) {
    const reloads: number[] = []
    const firsts: unknown[] = []
    let calls = 0
    const d: StreamDeps = {
      storage: { getItem: () => 'fixture token', removeItem: () => {} },
      fetch: () => {
        calls += 1
        // One stream, which ends; trying again waits for good.
        if (calls > 1) return new Promise<Response>(() => {})
        return Promise.resolve(new Response(`event: stream\ndata: {"stream":"s","build":"${theirs}"}\n\nevent: change\ndata: {"kinds":["work"]}\n\n`, { status: 200 }))
      },
      setTimeout: f => setTimeout(f, 0),
      clearTimeout: t => clearTimeout(t as ReturnType<typeof setTimeout>),
      build,
      reload: () => void reloads.push(1),
    }
    const notices: unknown[] = []
    const stop = connect(d, { first: f => void firsts.push(f), notice: n => void notices.push(n), lost: () => {}, signedOut: () => {} })
    for (let i = 0; i < 6; i += 1) await tick()
    stop()
    return { reloads, firsts, notices, calls }
  }

  it('a first event of another build loads again, ends the stream and hands nothing on', async () => {
    const s = await streamOf('b1', 'b2')
    expect(s.reloads).toEqual([1])
    expect(s.firsts).toEqual([])
    expect(s.notices).toEqual([])
    expect(s.calls).toBe(1)
  })

  it('a first event of its own build, or of any build to a dev page, is handed on', async () => {
    for (const [mine, theirs] of [['b1', 'b1'], ['dev', 'b2']]) {
      const s = await streamOf(mine, theirs)
      expect(s.reloads).toEqual([])
      expect(s.firsts).toEqual([{ stream: 's', build: theirs }])
      expect(s.notices).toEqual([{ kinds: ['work'] }])
    }
  })
})
