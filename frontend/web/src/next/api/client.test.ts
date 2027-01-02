import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { Outbox } from '../chat/outbox'
import { BUILD_HEADER, Stop } from './build'
import { client, type Deps, Refused, SessionMoved, SignedOut, together, Unreachable, Unreadable, withFiles } from './client'
import type { Post } from './conversation'
import { Live } from './live'
import type { Message } from './messages'
import { signIn, TOKEN_KEY } from './session'
import { connect, RETRY_MS, SILENT_MS, type StreamDeps } from './stream'

const tick = () => new Promise(r => setTimeout(r, 0))
/** The stream's pauses pass at once; its wait for a sign of the service does not. */
const pauses: StreamDeps['setTimeout'] = (f, ms) => setTimeout(f, ms === SILENT_MS ? ms : 0)

/** A client whose requests wait until the test answers them, each by the token it carried. */
function rig(first: string | null, build = 'dev') {
  const store = new Map<string, string>()
  if (first) store.set(TOKEN_KEY, first)
  const nav: string[] = []
  const stop = new Stop()
  const sent: { path: string; method: string; token: string | null }[] = []
  const waiting: ((r: Response) => void)[] = []
  const d: Deps = {
    storage: { getItem: k => store.get(k) ?? null, setItem: (k, v) => void store.set(k, v), removeItem: k => void store.delete(k) },
    navigate: p => void nav.push(p),
    build,
    stop,
    fetch: (input, init) => {
      const token = new Headers(init?.headers).get('authorization')?.replace('Bearer ', '') ?? null
      sent.push({ path: String(input), method: init?.method ?? 'GET', token })
      return new Promise<Response>(ok => waiting.push(ok))
    },
  }
  const answer = (r: Response) => waiting.shift()!(r)
  return { c: client(d), store, nav, sent, answer, stop }
}

const json = (status: number, body: unknown, headers?: HeadersInit) => new Response(JSON.stringify(body), { status, headers })

describe('a 401 acts only on the session it was sent with (page.md 21.2 rule 2)', () => {
  it('late_401_preserves_new_login', async () => {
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
      setTimeout: pauses,
      clearTimeout: t => clearTimeout(t as ReturnType<typeof setTimeout>),
      build: 'dev',
      stop: new Stop(),
    }
    const stop = connect(d, { first: () => {}, notice: () => {}, lost: () => {}, silent: () => {}, works: () => {}, signedOut: () => void (signedOut += 1) })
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

describe('one build (wire.md 3): an answer of another build stops the page; it never loads itself again', () => {
  const of = (build: string | null, status = 200, body: unknown = { items: [] }) =>
    new Response(JSON.stringify(body), { status, headers: build === null ? {} : { 'x-workriver-build': build } })
  /** Whether `p` settles within a few ticks. */
  async function settles(p: Promise<unknown>) {
    let settled = false
    void p.then(
      () => (settled = true),
      () => (settled = true),
    )
    for (let i = 0; i < 4; i += 1) await tick()
    return settled
  }

  it('an answer of another build stops the page, is handed on to no one and acted on in nothing: a 401 drops no session', async () => {
    for (const r of [of('b2'), of('b2', 404, { refused: { kind: 'not_here', code: 'x', params: {}, message: 'no' } }), of('b2', 401)]) {
      const t = rig('fixture token', 'b1')
      const read = t.c.get('/api/projects')
      t.answer(r)
      expect(await settles(read)).toBe(false)
      expect(t.stop.stopped).toBe(true)
      expect(t.nav).toEqual([])
      expect(t.store.get(TOKEN_KEY)).toBe('fixture token')
    }
  })

  it('once stopped, nothing more is sent: a read, a write and a sign-out wait for good', async () => {
    const t = rig('fixture token', 'b1')
    void t.c.get('/api/projects')
    t.answer(of('b2'))
    await tick()
    const before = t.sent.length
    const later = [t.c.get('/api/projects'), t.c.post('/api/todos', { title: 'x' }), t.c.signOut()]
    for (const p of later) expect(await settles(p)).toBe(false)
    expect(t.sent.length).toBe(before)
    expect(t.nav).toEqual([])
    expect(t.store.get(TOKEN_KEY)).toBe('fixture token')
  })

  it("a sign-out answered by another build ends no session here and goes nowhere", async () => {
    const t = rig('fixture token', 'b1')
    const out = t.c.signOut()
    t.answer(of('b2', 200, { signed_out: true }))
    expect(await settles(out)).toBe(false)
    expect(t.stop.stopped).toBe(true)
    expect(t.store.get(TOKEN_KEY)).toBe('fixture token')
    expect(t.nav).toEqual([])
  })

  it('an answer of its own build, or naming none, is handed on', async () => {
    for (const r of [of('b1'), of(null)]) {
      const t = rig('fixture token', 'b1')
      const read = t.c.get('/api/projects')
      t.answer(r)
      expect(await read).toEqual({ items: [] })
      expect(t.stop.stopped).toBe(false)
    }
  })

  it('a page that is no build (dev) compares nothing', async () => {
    const t = rig('fixture token', 'dev')
    const read = t.c.get('/api/projects')
    t.answer(of('b2'))
    expect(await read).toEqual({ items: [] })
    expect(t.stop.stopped).toBe(false)
  })

  it("other_build_keeps_login_and_stops", async () => {
    const store = new Map<string, string>()
    const stop = new Stop()
    const d = {
      storage: { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => void store.set(k, v), removeItem: (k: string) => void store.delete(k) },
      fetch: () => Promise.resolve(of('b2', 200, { token: 'given' })),
    }
    expect(await signIn(d, { name: 'case', password: 'synthetic fixture phrase' }, { build: 'b1', stop })).toBe('stopped')
    expect(stop.stopped).toBe(true)
    expect(store.get(TOKEN_KEY)).toBe('given')
    const refused = new Stop()
    expect(await signIn({ ...d, fetch: () => Promise.resolve(of('b2', 403, {})) }, { name: 'case', password: 'synthetic fixture phrase' }, { build: 'b1', stop: refused })).toBe('stopped')
    expect(refused.stopped).toBe(true)
  })

  /** The change stream of a page of `build`: each connection answers `answers[n]` (then waits for good). */
  async function streamOf(build: string, answers: (() => Response)[], stop = new Stop()) {
    const firsts: unknown[] = []
    const notices: unknown[] = []
    let lost = 0
    let signedOut = 0
    let calls = 0
    const store = new Map([[TOKEN_KEY, 'fixture token']])
    const d: StreamDeps = {
      storage: { getItem: k => store.get(k) ?? null, removeItem: k => void store.delete(k) },
      fetch: (_input, init) => {
        calls += 1
        const a = answers[calls - 1]
        if (!a) return new Promise<Response>((_ok, fail) => init?.signal?.addEventListener('abort', () => fail(new Error('aborted'))))
        return Promise.resolve(a())
      },
      setTimeout: pauses,
      clearTimeout: t => clearTimeout(t as ReturnType<typeof setTimeout>),
      build,
      stop,
    }
    const end = connect(d, { first: f => void firsts.push(f), notice: n => void notices.push(n), lost: () => void (lost += 1), silent: () => {}, works: () => {}, signedOut: () => void (signedOut += 1) })
    for (let i = 0; i < 8; i += 1) await tick()
    return { firsts, notices, get lost() { return lost }, signedOut, get calls() { return calls }, store, stop, end }
  }
  const events = (first: string) => () => new Response(`event: stream\ndata: ${first}\n\nevent: change\ndata: {"kinds":["work"]}\n\n`, { status: 200 })
  const opening = (build: string) => events(`{"stream":"s","build":"${build}"}`)

  it('a first event of another build stops the page and the stream, and hands nothing on', async () => {
    const s = await streamOf('b1', [opening('b2')])
    expect(s.stop.stopped).toBe(true)
    expect(s.firsts).toEqual([])
    expect(s.notices).toEqual([])
    expect(s.calls).toBe(1)
    expect(s.lost).toBe(0)
    s.end()
  })

  it("a change stream's 401 of another build drops no session and signs no one out", async () => {
    const s = await streamOf('b1', [() => new Response('', { status: 401, headers: { 'x-workriver-build': 'b2' } })])
    expect(s.stop.stopped).toBe(true)
    expect(s.store.get(TOKEN_KEY)).toBe('fixture token')
    expect(s.signedOut).toBe(0)
    expect(s.calls).toBe(1)
    s.end()
  })

  it('a first event that reads as none hands on no notice: the connection ends and is tried again', async () => {
    for (const bad of ['not json', '{"stream":"s"}', 'null', '{"stream":1,"build":"b1"}']) {
      const s = await streamOf('b1', [events(bad), opening('b1')])
      expect(s.firsts).toEqual([{ stream: 's', build: 'b1' }])
      expect(s.notices).toEqual([{ kinds: ['work'] }])
      expect(s.calls).toBeGreaterThanOrEqual(2)
      expect(s.stop.stopped).toBe(false)
      s.end()
    }
  })

  it('a page stopped by another answer ends its stream at once, and a stopped page opens none', async () => {
    const stop = new Stop()
    const s = await streamOf('b1', [opening('b1')], stop)
    expect(s.firsts).toHaveLength(1)
    const lostBefore = s.lost
    stop.stop()
    for (let i = 0; i < 6; i += 1) await tick()
    expect(s.lost).toBe(lostBefore)
    const callsThen = s.calls
    for (let i = 0; i < 6; i += 1) await tick()
    expect(s.calls).toBe(callsThen)
    const none = await streamOf('b1', [opening('b1')], stop)
    expect(none.calls).toBe(0)
    expect(none.signedOut).toBe(0)
    none.end()
  })

  it('a first event of its own build, or of any build to a dev page, is handed on', async () => {
    for (const [mine, theirs] of [['b1', 'b1'], ['dev', 'b2']] as const) {
      const s = await streamOf(mine, [opening(theirs)])
      expect(s.stop.stopped).toBe(false)
      expect(s.firsts).toEqual([{ stream: 's', build: theirs }])
      expect(s.notices).toEqual([{ kinds: ['work'] }])
      s.end()
    }
  })
})

describe('the requests of one read, together', () => {
  const no = (code: string) => new Refused(422, { kind: 'invalid', code, params: {}, message: code })
  it('when they disagree: a refusal before no answer, wherever it stands; no answer before the answers; else all, in order', async () => {
    const cut = new Unreachable()
    const [one, two] = [no('one'), no('two')]
    const end = (...parts: unknown[]) => together(parts.map(p => (p instanceof Error ? Promise.reject(p) : Promise.resolve(p)))).catch((e: unknown) => e)
    expect(await end('answer', cut, one)).toBe(one)
    expect(await end(one, cut, 'answer')).toBe(one)
    expect(await end(cut, one, two)).toBe(one)
    expect(await end('answer', cut)).toBe(cut)
    expect(await end('a', 'b')).toEqual(['a', 'b'])
  })
})

describe('nothing from the service for 40 s (page.md 11): the connection is lost', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())
  const wait = (ms: number) => vi.advanceTimersByTimeAsync(ms)
  const bytes = (text: string) => new TextEncoder().encode(text)

  /**
   * The page's stream, reads, writes and messages over one network, put together as main.tsx does.
   * A request waits until the test answers it; ended by the page, it and its answer's body fail,
   * as the browser's do.
   */
  async function page(build = 'dev') {
    interface Sent {
      path: string
      method: string
      body: unknown
      credentials?: RequestCredentials
      ended: boolean
      /** Answers with a body that stays open: how to send on it, and to end it. */
      open(): { say(text: string): Promise<void>; close(): Promise<void> }
      answer(r: Response): void
      /** The network refuses it. */
      fail(): void
    }
    const sent: Sent[] = []
    const store = new Map([[TOKEN_KEY, 'fixture token']])
    const d = {
      storage: { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => void store.set(k, v), removeItem: (k: string) => void store.delete(k) },
      fetch: (input: RequestInfo | URL, init?: RequestInit) =>
        new Promise<Response>((answer, fail) => {
          // As in the browser, one whose signal has ended already is not sent.
          if (init?.signal?.aborted) return fail(init.signal.reason)
          let body: ReadableStreamDefaultController<Uint8Array> | undefined
          const s: Sent = {
            path: String(input),
            method: init?.method ?? 'GET',
            body: typeof init?.body === 'string' ? JSON.parse(init.body) : undefined,
            credentials: init?.credentials,
            ended: false,
            open: () => {
              answer(new Response(new ReadableStream<Uint8Array>({ start: c => void (body = c) })))
              return {
                say: async text => {
                  body!.enqueue(bytes(text))
                  await wait(0)
                },
                close: async () => {
                  body!.close()
                  body = undefined
                  await wait(0)
                },
              }
            },
            answer,
            fail: () => fail(new TypeError('refused')),
          }
          sent.push(s)
          init?.signal?.addEventListener('abort', () => {
            s.ended = true
            const e = new DOMException('ended by the page', 'AbortError')
            fail(e)
            body?.error(e)
          })
        }),
      navigate: () => {},
      build,
      stop: new Stop(),
    }
    const c = client(d)
    const live = new Live({ hidden: () => false }, () => 0)
    const outbox = new Outbox(p => c.post('/api/chat/post', { draft: p.draft }))
    const end = connect(
      { ...d, setTimeout: (f, ms) => setTimeout(f, ms), clearTimeout: t => clearTimeout(t as ReturnType<typeof setTimeout>) },
      {
        first: () => {
          live.first()
          outbox.release()
        },
        notice: n => live.notice(n),
        lost: () => live.lost(),
        silent: () => c.silent(),
        works: () => c.works(),
        signedOut: () => {},
      },
    )
    const to = (path: string) => sent.filter(s => s.path === path)
    const streams = () => to('/api/changes')
    /** The service takes the stream's last request: its first event comes. */
    const connected = async () => {
      const s = streams().at(-1)!.open()
      await s.say(`event: stream\ndata: {"stream":"s","build":"${build}"}\n\n`)
      expect(live.connection.connected).toBe(true)
      return s
    }
    /** The try after a silence, `k` pauses on: it asks on every connection the browser keeps. */
    const asked = async (k = 0) => {
      const before = to('/api/session').length
      await wait(RETRY_MS[k]!)
      const all = to('/api/session').slice(before)
      // As many of each kind, for a browser keeps them apart.
      expect(['omit', 'same-origin'].map(k => all.filter(s => s.credentials === k).length)).toEqual([6, 6])
      return all
    }
    /** The service answers one of them, and then the stream. */
    const back = async () => {
      ;(await asked())[5]!.answer(json(200, {}))
      await wait(0)
      return connected()
    }
    return { c, live, outbox, end, to, streams, connected, asked, back, stop: d.stop, stream: await connected() }
  }

  it('one that sends only keepalives stays, however long; each byte counts as a sign', async () => {
    const p = await page()
    for (let k = 0; k < 40; k += 1) {
      await wait(15_000)
      await p.stream.say(':\n\n')
    }
    await wait(SILENT_MS - 1)
    await p.stream.say(':')
    await wait(SILENT_MS - 1)
    expect([p.live.connection.connected, p.streams().length]).toEqual([true, 1])
  })

  it('is said when they have passed, not before; the connection ends and is made again', async () => {
    const p = await page()
    await wait(SILENT_MS - 1)
    expect([p.live.connection.connected, p.streams()[0]!.ended]).toEqual([true, false])
    await wait(1)
    expect([p.live.connection.connected, p.streams()[0]!.ended]).toEqual([false, true])
    await p.back()
    expect(p.streams()).toHaveLength(2)
    // The new one is watched as the first was.
    await wait(SILENT_MS)
    expect(p.live.connection.connected).toBe(false)
  })

  it('a try that gets no answer, or no byte after its head, is ended and made again too', async () => {
    const p = await page()
    await wait(SILENT_MS)
    const none = await p.asked(0)
    await wait(SILENT_MS)
    expect(none.every(s => s.ended)).toBe(true)
    const some = await p.asked(1)
    some[0]!.answer(json(200, {}))
    await wait(0)
    p.streams()[1]!.open()
    await wait(SILENT_MS)
    expect(p.streams().map(s => s.ended)).toEqual([true, true])
    ;(await p.asked(2))[0]!.answer(json(200, {}))
    await wait(0)
    await p.connected()
  })

  it('a try after it leaves no connection from before to be used: the first answer ends the other requests, then the stream opens', async () => {
    const p = await page()
    await wait(SILENT_MS)
    const all = await p.asked()
    expect(p.streams()).toHaveLength(1)
    // An answer of any kind is one.
    all[3]!.answer(json(503, {}))
    await wait(0)
    expect(all.filter((s, k) => k !== 3 && !s.ended)).toEqual([])
    expect(p.streams()).toHaveLength(2)
    const s = await p.connected()
    // Only after a silence: one the service ends itself is made again as it is.
    await s.close()
    await wait(RETRY_MS[0])
    expect([p.to('/api/session').length, p.streams().length]).toEqual([12, 3])
  })

  it.each(['before a try', 'during one', 'after one refused', 'after one silent too'])('what is asked after it, %s, ends at once as unanswered, and is never sent', async when => {
    const p = await page()
    await wait(SILENT_MS)
    let k = 0
    if (when !== 'before a try') {
      const all = await p.asked(k++)
      if (when === 'after one refused') for (const s of all) s.fail()
      if (when !== 'during one') await wait(when === 'after one refused' ? 0 : SILENT_MS)
    }
    const ends: unknown[] = []
    for (const asked of [p.c.post('/api/todos', { title: 'none' }), p.c.postForm('/api/tasks/t/notes', new FormData()), p.c.get('/api/projects'), p.c.bytes('/api/attachments/a'), p.c.signOut()])
      asked.catch((e: unknown) => ends.push(e))
    p.outbox.add({ draft: 'one', message: { id: 'draft:one' } as Message, post: async () => ({ draft: 'one' }) as Post })
    await wait(0)
    expect(ends.map(e => e instanceof Unreachable)).toEqual([true, true, true, true, true])
    expect(p.outbox.snapshot().map(i => i.state)).toEqual(['held'])
    const all = when === 'during one' ? p.to('/api/session') : await p.asked(k)
    all[0]!.answer(json(200, {}))
    await wait(0)
    await p.connected()
    await wait(SILENT_MS - 1)
    // The message goes once, as any that is held does.
    expect(['/api/todos', '/api/tasks/t/notes', '/api/projects', '/api/attachments/a', '/api/sign-out', '/api/chat/post'].map(x => p.to(x).length)).toEqual([0, 0, 0, 0, 0, 1])
  })

  it('what is asked once a connection works gets its own answer, however late, the stream not there yet', async () => {
    const p = await page()
    await wait(SILENT_MS)
    ;(await p.asked())[0]!.answer(json(200, {}))
    await wait(0)
    const asked = [p.c.post('/api/todos', { title: 'once' }), p.c.get('/api/projects'), p.c.signOut()]
    await p.connected()
    await wait(SILENT_MS - 1)
    const paths = ['/api/todos', '/api/projects', '/api/sign-out']
    expect(paths.map(x => p.to(x).map(s => s.ended))).toEqual([[false], [false], [false]])
    for (const x of paths) p.to(x)[0]!.answer(json(200, { x }))
    expect(await Promise.all(asked)).toEqual([{ x: '/api/todos' }, { x: '/api/projects' }, undefined])
  })

  it('a try after it answered by another build stops the page: no stream, and nothing asked is sent', async () => {
    const p = await page('mine')
    await wait(SILENT_MS)
    p.c.post('/api/todos').catch(() => {})
    const all = await p.asked()
    // Before anything else of the answer, a refused session among it.
    all[0]!.answer(json(401, {}, { [BUILD_HEADER]: 'theirs' }))
    await wait(SILENT_MS)
    expect([p.stop.stopped, p.streams().length, p.to('/api/todos').length, vi.getTimerCount()]).toEqual([true, 1, 0, 0])
  })

  it('a try after it that is refused leaves the next one as careful', async () => {
    const p = await page()
    await wait(SILENT_MS)
    for (const s of await p.asked(0)) s.fail()
    await wait(0)
    await p.asked(1)
  })

  it('a read without its answer, or the rest of it, ends too: it is made again once connected, and by the next notice', async () => {
    for (const begun of [false, true]) {
      const p = await page()
      let shown = 0
      p.live.open({ kinds: ['work'], read: async () => void (await p.c.get('/api/projects'), (shown += 1)) })
      if (begun) await p.to('/api/projects')[0]!.open().say('{"items":')
      await wait(SILENT_MS)
      expect(p.to('/api/projects').map(s => s.ended)).toEqual([true])
      const s = await p.back()
      expect(p.to('/api/projects').map(s => s.ended)).toEqual([true, false])
      p.to('/api/projects')[1]!.answer(json(200, {}))
      await wait(1000)
      expect(shown).toBe(1)
      await s.say('event: change\ndata: {"kinds":["work"]}\n\n')
      expect(p.to('/api/projects')).toHaveLength(3)
      p.end()
    }
  })

  it('a write without its answer is told as that, and is never sent again', async () => {
    const p = await page()
    const said = p.c.post('/api/approvals/a/answer', {}).catch((e: unknown) => e)
    const form = p.c.postForm('/api/tasks/t/notes', new FormData()).catch((e: unknown) => e)
    await wait(SILENT_MS)
    expect(await said).toBeInstanceOf(Unreachable)
    expect(await form).toBeInstanceOf(Unreachable)
    await p.back()
    await wait(SILENT_MS - 1)
    expect([p.to('/api/approvals/a/answer').length, p.to('/api/tasks/t/notes').length]).toEqual([1, 1])
  })

  it('a message without its answer is held, and sent again once, under its draft, when connected', async () => {
    const p = await page()
    p.outbox.add({ draft: 'one', message: { id: 'draft:one' } as Message, post: async () => ({ draft: 'one' }) as Post })
    await wait(SILENT_MS)
    expect(p.outbox.snapshot().map(i => i.state)).toEqual(['held'])
    await p.back()
    const posts = p.to('/api/chat/post')
    expect(posts.map(s => s.body)).toEqual([{ draft: 'one' }, { draft: 'one' }])
    posts[1]!.answer(json(200, {}))
    await wait(1000)
    expect([p.outbox.snapshot().map(i => i.state), p.to('/api/chat/post').length]).toEqual([['sent'], 2])
  })

  it('one the service ends itself ends no other request: they get their answers', async () => {
    const p = await page()
    const read = p.c.get('/api/projects')
    await p.stream.close()
    expect(p.live.connection.connected).toBe(false)
    // Nor does one asked meanwhile wait for anything.
    const write = p.c.post('/api/todos')
    expect(p.to('/api/todos')).toHaveLength(1)
    await wait(RETRY_MS[0])
    await p.connected()
    for (const path of ['/api/projects', '/api/todos']) p.to(path)[0]!.answer(json(200, { path }))
    expect(await Promise.all([read, write])).toEqual([{ path: '/api/projects' }, { path: '/api/todos' }])
  })

  it('a stream that was stopped leaves no timer', async () => {
    const p = await page()
    expect(vi.getTimerCount(), 'connected and idle: the one').toBe(1)
    p.end()
    await wait(0)
    expect(vi.getTimerCount()).toBe(0)
  })
})

// A browser says of a file that changed or went on the disk only that nothing was sent, as of a
// service that is not there.
it('a write whose file can no longer be read says so and names it; one whose files are there has no answer', async () => {
  const c = client({ storage: { getItem: () => 't', setItem: () => {}, removeItem: () => {} }, navigate: () => {}, build: 'dev', stop: new Stop(), fetch: async () => Promise.reject(new TypeError('Failed to fetch')) })
  const there = new File(['x'], 'there.txt'), gone = new File(['x'], 'gone.txt')
  vi.spyOn(File.prototype, 'arrayBuffer').mockImplementation(function (this: File) { return this.name === 'gone.txt' ? Promise.reject(new DOMException('', 'NotReadableError')) : Promise.resolve(new ArrayBuffer(1)) })
  const why = (...files: File[]) => c.postForm('/api/chat/post', withFiles('post', {}, files)).catch((e: unknown) => e)
  expect(await why(there)).toBeInstanceOf(Unreachable)
  expect(await why(there, gone)).toEqual(new Unreadable('gone.txt'))
  vi.restoreAllMocks()
  // It is the post's own refusal: it does not wait for the service to come back.
  const outbox = new Outbox(() => Promise.reject(new Unreadable('gone.txt')))
  outbox.add({ draft: 'd', message: { id: 'd' } as Message, post: async () => ({}) as Post })
  await tick()
  expect(outbox.snapshot()).toMatchObject([{ state: 'refused', error: { file: 'gone.txt' } }])
})
