// The page's session (page.md 21.2 rule 2): a token in this origin's storage, sent as a
// header to this origin's /api alone.
import { createServer, type Server } from 'node:http'
import type { Request, Response } from '@playwright/test'
import { daemon, forward, freePort, project, signIn } from './daemon'
import { enter, expect, fixedTest, test } from './fixtures'

test('with_no_session_the_shell_shows_sign_in_and_no_data', async ({ page, d }) => {
  const api: string[] = []
  page.on('request', r => new URL(r.url()).pathname.startsWith('/api/') && api.push(r.url()))
  await page.goto(`${d.origin}/p/anything`)
  await expect(page).toHaveURL(`${d.origin}/sign-in`)
  await expect(page.getByText('workriver open', { exact: true })).toBeVisible()
  await expect(page.locator('[data-level]')).toHaveCount(0)
  expect(api).toEqual([])
})

test('a_reload_and_a_new_tab_keep_the_session', async ({ page, context, d }) => {
  await signIn(page, d)
  await expect(page.locator('[data-project="harbor"]')).toBeVisible()
  await page.reload()
  await expect(page.locator('[data-project="harbor"]')).toBeVisible()
  const other = await context.newPage()
  await other.goto(`${d.origin}/`)
  await expect(other.locator('[data-project="harbor"]')).toBeVisible()
  expect(new URL(other.url()).pathname).not.toBe('/sign-in')
})

test('another_loopback_port_gets_nothing_of_the_session', async ({ page, context, d }) => {
  // A plain server on a second port: it reads what it can of the browser's storage.
  const plainPort = await freePort()
  const plain: Server = createServer((_, res) => {
    res.setHeader('content-type', 'text/html')
    res.end('<!doctype html><title>plain</title><p>plain</p>')
  })
  await new Promise<void>(ok => plain.listen(plainPort, '127.0.0.1', ok))
  // A second daemon on a third.
  const e = await daemon('demo')
  const requests: Request[] = []
  context.on('request', r => requests.push(r))
  try {
    await signIn(page, d)
    await expect(page.locator('[data-project="harbor"]')).toBeVisible()
    const tokenD = await page.evaluate(() => localStorage.getItem('workriver.session'))
    expect(tokenD).toBeTruthy()

    const p2 = await context.newPage()
    await p2.goto(`http://127.0.0.1:${plainPort}/`)
    expect(await p2.evaluate(() => Object.keys(localStorage))).toEqual([])

    // The second daemon's page knows no session: it signs in with its own.
    await p2.goto(`${e.origin}/`)
    await expect(p2).toHaveURL(`${e.origin}/sign-in`)
    await signIn(p2, e)
    await expect(p2.locator('[data-level="one"] [data-project]').first()).toBeVisible()
    const tokenE = await p2.evaluate(() => localStorage.getItem('workriver.session'))
    expect(tokenE).toBeTruthy()
    expect(tokenE).not.toBe(tokenD)

    // The first is still signed in with its own.
    await page.reload()
    await expect(page.locator('[data-project="harbor"]')).toBeVisible()

    // No request carries a token to another origin than the one whose token it is.
    for (const r of requests) {
      const auth = await r.headerValue('authorization')
      const origin = new URL(r.url()).origin
      if (origin === `http://127.0.0.1:${plainPort}`) expect(auth, r.url()).toBeNull()
      if (auth === `Bearer ${tokenD}`) expect(origin, r.url()).toBe(d.origin)
      if (auth === `Bearer ${tokenE}`) expect(origin, r.url()).toBe(e.origin)
      if (auth !== null) expect(new URL(r.url()).pathname.startsWith('/api/'), r.url()).toBe(true)
    }
    expect(requests.some(r => new URL(r.url()).origin === `http://127.0.0.1:${plainPort}`)).toBe(true)
  } finally {
    await e.stop()
    plain.close()
  }
})

test('a refused token goes to the one sign-in path', async ({ page, d }) => {
  await signIn(page, d)
  await expect(page.locator('[data-project="harbor"]')).toBeVisible()
  // The refused token is put where the reloaded document starts, once: a token changed under
  // the open page is one its next read (a notice's) is refused with, and the page then goes to
  // the sign-in path itself, cutting the reload short. The reloaded page goes there as soon as
  // its first read is refused, perhaps before its own load: the reload is done at its commit.
  await page.addInitScript(() => {
    if (sessionStorage.getItem('refused-once')) return
    sessionStorage.setItem('refused-once', '1')
    localStorage.setItem('workriver.session', 'not-a-token')
  })
  await page.reload({ waitUntil: 'commit' })
  await expect(page).toHaveURL(`${d.origin}/sign-in`)
  expect(await page.evaluate(() => localStorage.getItem('workriver.session'))).toBeNull()
})

// The tests' own sign-in (daemon.ts) is done only when the page keeps the session: the page
// takes the code out of the address before it posts it, so a test that went on at that point
// could leave the page while the exchange is in flight and find itself signed out.
test('fixture_waits_for_stored_session', async ({ page, d }) => {
  await signIn(page, d, { path: '/?perf=1' })
  expect(await page.evaluate(() => localStorage.getItem('workriver.session') !== null)).toBe(true)
  expect(new URL(page.url()).search).toBe('?perf=1')
  await page.goto(`${d.origin}/`)
  await expect(page.locator('[data-project="harbor"]')).toBeVisible()
  expect(new URL(page.url()).pathname).not.toBe('/sign-in')
})

fixedTest('restart_keeps_login_and_refreshes_positions', async ({ page, d }) => {
  const net = await forward(d)
  try {
    await enter(page, d, 'harbor', net)
    const chat = page.locator('[data-conversation-list]')
    await expect(chat).toHaveAttribute('data-end', '')
    net.cut()
    await expect(page.locator('[data-connection="lost"]')).toBeVisible()
    await d.restart()
    // The old stream could not have announced this card.
    const harbor = await project(d, 'harbor')
    const add = await d.api.post(`/api/projects/${harbor.id}/todos`, { title: 'After restart' })
    expect(add.status).toBe(200)
    const start = await d.api.post(`/api/todos/${add.body.todo.id}/start`)
    expect(start.status).toBe(200)
    const opening = page.waitForResponse(r => new URL(r.url()).pathname === '/api/changes')
    const resumed: Response[] = []
    page.on('response', r => {
      const url = new URL(r.url())
      if (url.pathname === '/api/chat' && url.searchParams.has('after')) resumed.push(r)
    })
    net.restore()
    expect((await opening).status()).toBe(200)
    // The session outlives the process. Its positions use a process key.
    await expect(chat).toHaveAttribute('data-last', start.body.card)
    expect(resumed[0]?.status()).toBe(422)
    expect((await resumed[0]!.json()).refused.code).toBe('position.invalid')
    await expect(page.locator('[data-connection="lost"]')).toHaveCount(0)
  } finally {
    await net.close()
  }
})
