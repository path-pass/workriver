// The page kept live (page.md 21.2 items 2 and 4): one stream; on every (re)connection every
// open view reads again; offline, what is shown stays and the strip at the foot says so.
import { readdirSync } from 'node:fs'
import { resolve } from 'node:path'
import type { Page } from '@playwright/test'
import { pageClient, project, signIn, type Daemon, type Forward } from './daemon'
import { enter, expect, fixedTest, idleTeamlead, placeOf, positioned, row, settled, test } from './fixtures'

test('a_change_while_disconnected_is_read_after_the_reconnection', async ({ page, d, net }) => {
  await enter(page, d, 'harbor', net)
  await expect(page.locator('[data-connection="lost"]')).toHaveCount(0)
  // Silence first (the daemon's start settles), so that nothing but the reconnection can
  // make the page read: one commit while no connection is open, then silence.
  await settled(page)
  net.cut()
  await expect(page.locator('[data-connection="lost"]')).toBeVisible()
  // A change made while the page has no stream: no notice reaches it.
  const harbor = await project(d, 'harbor')
  const w = await d.api.post(`/api/projects/${harbor.id}/intents`, { title: 'Made while away', goal: 'A change the page has not heard of.' })
  expect(w.status).toBe(200)
  await page.waitForTimeout(1500)
  await expect(page.locator('[data-level="two"]')).not.toContainText('Made while away')
  net.restore()
  // The stream's first event: every open view reads again.
  await expect(page.locator('[data-level="two"]')).toContainText('Made while away')
  await expect(page.locator('[data-connection="lost"]')).toHaveCount(0)
})

test('a_lost_connection_keeps_what_is_shown_and_reads_again_when_back', async ({ page, d, net }) => {
  await enter(page, d, 'harbor', net)
  await expect(row(page, 'i13')).toBeVisible()
  await settled(page)
  let reads = 0
  page.on('request', r => /\/api\/projects\/[^/]+\/sidebar/.test(r.url()) && reads++)
  net.cut()
  await expect(page.locator('[data-connection="lost"]')).toBeVisible()
  // What was shown stays: no empty list, no failure in its place.
  await expect(row(page, 'i13')).toBeVisible()
  await expect(page.locator('[data-failed]')).toHaveCount(0)
  const before = reads
  net.restore()
  await expect(page.locator('[data-connection="lost"]')).toHaveCount(0)
  await expect.poll(() => reads).toBeGreaterThan(before)
  await expect(row(page, 'i13')).toBeVisible()
})

fixedTest('the stream is one request while nothing changes', async ({ page, d }) => {
  const api: string[] = []
  page.on('request', r => new URL(r.url()).pathname.startsWith('/api/') && api.push(new URL(r.url()).pathname))
  await enter(page, d, 'harbor')
  await settled(page)
  const quiet = api.length
  await page.waitForTimeout(5000)
  expect(api.slice(quiet)).toEqual([])
  expect(api.filter(p => p === '/api/changes')).toHaveLength(1)
})

/** The page's clock goes on by as long as the page waits for a sign of the service (`SILENT_MS`, api/stream.ts), and stands there. */
const silent = async (page: Page) => page.clock.pauseAt(await page.evaluate(() => Date.now() + 40_000))

test('a_connection_that_died_silently_is_said_and_made_again_and_nothing_is_lost_or_done_twice', async ({ page, d, net }) => {
  const i = await idleTeamlead(d)
  const say = async (text: string) => {
    const r = await d.api.post<{ message: { id: string } }>('/api/chat/post', { place: `intent:${i.intent}`, to: 'teamlead', text })
    expect(r.status).toBe(200)
    return r.body.message.id
  }
  // Enough of an output to go up in.
  for (let k = 1; k <= 12; k++) await say(`Before the silence, ${k}`)
  await page.clock.install()
  await page.setViewportSize({ width: 1440, height: 640 })
  await signIn(page, d, { port: net.port, path: `/p/${i.project}/i/${i.intent}?view=agents&agent=${i.lead}` })
  const strip = page.locator('[data-connection]')
  const chat = page.locator('[data-conversation-list]')
  const output = page.locator('[data-output-list]')
  const message = (id: string) => chat.locator(`[data-message="${id}"]`)
  const prompt = (text: string) => output.locator('[data-seq]').filter({ hasText: text })
  const box = page.locator('[data-composer] [data-box]')
  await expect(prompt('Before the silence, 12')).toBeInViewport()

  /** The reader goes up in the list `scope`; gives the check that the row then in its middle has not moved. */
  const goUp = async (scope: '[data-output-list]' | '[data-conversation-list]', rows: string) => {
    const scroller = page.locator(scope).locator('[data-virtuoso-scroller], [data-scroller]')
    await scroller.hover()
    // Turn by turn: the first can come while the list still puts itself at its end.
    await expect.poll(async () => {
      await page.mouse.wheel(0, -200)
      return scroller.evaluate(e => e.scrollHeight - e.clientHeight - e.scrollTop)
    }).toBeGreaterThan(300)
    await settled(page)
    const row = await scroller.evaluate((s, rows) => {
      const v = s.getBoundingClientRect()
      const e = [...s.querySelectorAll<HTMLElement>(`[${rows}]`)].find(e => e.getBoundingClientRect().bottom > v.top + v.height / 2)!
      return `[${rows}="${e.getAttribute(rows)}"]`
    }, rows)
    await positioned(page, scope, row)
    const { above } = await placeOf(page, scope, row)
    return async () => {
      await positioned(page, scope, row)
      // once: `positioned` has waited for the list to be at rest.
      expect(Math.abs((await placeOf(page, scope, row)).above - above), `${scope} ${row}`).toBeLessThanOrEqual(1)
    }
  }
  /** Every connection goes silent: the stream's, and as many idle ones as a browser keeps beside it. */
  const goSilent = async (last: string) => {
    await expect(message(await say(last))).toBeInViewport()
    await settled(page)
    await page.evaluate(() => Promise.all(Array.from({ length: 5 }, () => fetch('/api/session', { cache: 'no-store', credentials: 'omit' }).then(r => r.text()))))
    await expect(strip).toHaveAttribute('data-connection', 'connected')
    expect(net.silence()).toBeGreaterThanOrEqual(6)
  }

  const outputStays = await goUp('[data-output-list]', 'data-seq')
  await goSilent('Just before the silence')
  const sent: { path: string; body: string | null }[] = []
  page.on('request', r => sent.push({ path: new URL(r.url()).pathname + new URL(r.url()).search, body: r.method() === 'POST' ? r.postData() : null }))
  // What the user does meanwhile reaches the service: its answers do not come.
  await box.fill('Sent into the silence')
  await box.press('ControlOrMeta+Enter')
  await box.fill('half a sent')
  await page.getByRole('button', { name: 'New intent' }).click()
  const dialog = page.getByRole('dialog')
  await dialog.getByLabel('Title').fill('Asked for once')
  await dialog.getByLabel('Goal').fill('Its answer never came.')
  await dialog.getByRole('button', { name: 'Add', exact: true }).click()
  const intents = async () => (await d.api.get<{ items: { title: string }[] }>(`/api/projects/${i.project}/sidebar`)).items.map(x => x.title)
  await expect.poll(intents).toContain('Asked for once')
  const missed = [await say('Missed, 1'), await say('Missed, 2'), await say('Missed, 3')]
  await expect(strip).toHaveAttribute('data-connection', 'connected')

  await silent(page)
  await expect(strip).toHaveAttribute('data-connection', 'lost')
  await expect(strip).toContainText('Not connected')
  await expect(dialog.getByRole('alert')).toContainText('the service does not answer')
  await expect(chat.locator('[data-row^="draft:"]')).toContainText('not sent yet')

  const before = sent.length
  net.restore()
  await page.clock.resume()
  await expect(strip).toHaveAttribute('data-connection', 'connected')
  // What was open is read again: the lists on from where they were, the missed ones and the one sent below.
  await expect(page.locator('[data-level="two"]')).toContainText('Asked for once')
  for (const id of missed) await expect(message(id)).toHaveCount(1)
  await expect(chat.locator('[data-row^="draft:"]')).toHaveCount(0)
  await expect(chat.locator('[data-author="user"]').filter({ hasText: 'Sent into the silence' })).toHaveCount(1)
  await expect(chat.locator('[data-message]').last()).toBeInViewport()
  await settled(page)
  await outputStays()
  const after = sent.slice(before).map(s => s.path)
  for (const [list, path] of [['the conversation', '/api/chat?'], ['the output', `/api/agents/${i.lead}/output`]] as const) {
    const reads = after.filter(p => p.startsWith(path))
    expect(reads.filter(p => /[?&]after=/.test(p)).length, `${list}, read on from its position`).toBeGreaterThan(0)
    expect(reads.filter(p => !/[?&](after|before)=/.test(p)), `${list}, read anew`).toEqual([])
  }
  // The message went twice under one draft id, and is there once; the press went once, and says so still.
  const posts = sent.filter(s => s.path === '/api/chat/post').map(s => JSON.parse(s.body!).draft)
  expect(posts).toEqual([posts[0], posts[0]])
  const { messages } = await d.api.get<{ messages: { text: string }[] }>(`/api/chat?place=intent:${i.intent}&limit=200`)
  expect(messages.filter(m => m.text === 'Sent into the silence')).toHaveLength(1)
  await expect(dialog.getByRole('alert')).toContainText('the service does not answer')
  expect(sent.filter(s => s.path === `/api/projects/${i.project}/intents` && s.body !== null)).toHaveLength(1)
  expect((await intents()).filter(t => t === 'Asked for once')).toHaveLength(1)
  await page.keyboard.press('Escape')
  await expect(dialog).toHaveCount(0)
  await expect(box).toHaveValue('half a sent')

  // Once more, the reader up in the conversation and at the end of the output.
  await output.locator('[data-virtuoso-scroller]').evaluate(e => (e.scrollTop = e.scrollHeight))
  await expect(prompt('Missed, 3')).toBeInViewport()
  await goSilent('Just before the second silence')
  const chatStays = await goUp('[data-conversation-list]', 'data-message')
  await say('Missed, the last')
  await silent(page)
  await expect(strip).toHaveAttribute('data-connection', 'lost')
  net.restore()
  await page.clock.resume()
  await expect(strip).toHaveAttribute('data-connection', 'connected')
  await expect(prompt('Missed, the last')).toBeInViewport()
  await settled(page)
  await chatStays()
})

/**
 * Signed in through `net`, on the page's clock, at rest; then nothing comes any more on the
 * connections there are, as many idle ones as a browser keeps for pages and modules among them.
 * Once that is said, a new connection works.
 */
async function gone(page: Page, d: Daemon, net: Forward, then = async () => {}) {
  await page.clock.install()
  await enter(page, d, 'harbor', net)
  await settled(page)
  await page.evaluate(() => Promise.all(Array.from({ length: 6 }, () => fetch('/sign-in', { cache: 'no-store' }).then(r => r.text()))))
  expect(net.silence()).toBeGreaterThanOrEqual(6)
  await then()
  await silent(page)
  await expect(page.locator('[data-connection]')).toHaveAttribute('data-connection', 'lost')
  net.restore()
}

/** Presses "Add" on a new intent called `title`; gives the dialog. */
async function addIntent(page: Page, title: string) {
  await page.getByRole('button', { name: 'New intent' }).click()
  const dialog = page.getByRole('dialog')
  await dialog.getByLabel('Title').fill(title)
  await dialog.getByLabel('Goal').fill('Pressed around a silence.')
  await dialog.getByRole('button', { name: 'Add', exact: true }).click()
  return dialog
}

test('what_is_done_as_soon_as_a_connection_works_again_gets_its_own_answer_however_late', async ({ page, d, net }) => {
  await gone(page, d, net)
  // A connection works once the page asks for its stream, which is not there until `open`.
  let open!: () => void
  const opened = new Promise<void>(ok => (open = ok))
  let asked = false
  await page.route('**/api/changes', async r => {
    asked = true
    await opened
    await r.continue()
  })
  // The service writes; its answer is on its way until `answered`.
  let answered!: () => void
  const late = new Promise<void>(ok => (answered = ok))
  let posts = 0
  await page.route(/\/api\/projects\/[^/]+\/intents$/, async r => {
    posts++
    const response = await r.fetch()
    await late
    await r.fulfill({ response })
  })
  await page.clock.resume()
  await expect.poll(() => asked).toBe(true)
  const dialog = await addIntent(page, 'Made meanwhile')
  open()
  await expect(page.locator('[data-connection]')).toHaveAttribute('data-connection', 'connected')
  // Read again since: the page shows what was written before its answer is there.
  await expect(page.locator('[data-level="two"]')).toContainText('Made meanwhile')
  await settled(page)
  await expect(dialog.getByRole('alert')).toHaveCount(0)
  answered()
  await expect(dialog).toHaveCount(0)
  await expect(page).toHaveURL(/\/i\/[^/]+$/)
  expect(posts).toBe(1)
  await expect(page.locator('[data-level="two"] [data-intent]').filter({ hasText: 'Made meanwhile' })).toHaveCount(1)
})

/**
 * Signed in and at rest, the page has had no sign of the service for as long as it waits for one,
 * and asks whether a connection works: it gets no answer before `answer`. What the page writes
 * from then on is in `writes`. The connections themselves work, for another tab's sake.
 */
async function asking(page: Page, d: Daemon) {
  await page.clock.install()
  await enter(page, d, 'harbor')
  await settled(page)
  let answer!: () => void
  const answered = new Promise<void>(ok => (answer = ok))
  await page.route('**/api/session', async r => {
    await answered
    await r.continue()
  })
  // Longer than `SILENT_MS`. The service still sends: a byte read during the jump begins the wait anew.
  await expect.poll(async () => {
    await page.clock.fastForward(45_000)
    return page.locator('[data-connection]').getAttribute('data-connection')
  }).toBe('lost')
  const writes: string[] = []
  page.on('request', r => r.method() === 'POST' && writes.push(new URL(r.url()).pathname))
  const { id } = await project(d, 'harbor')
  const titles = async () => (await d.api.get<{ items: { title: string }[] }>(`/api/projects/${id}/sidebar`)).items.map(i => i.title)
  return { answer, writes, titles }
}

const signOut = async (page: Page) => {
  await page.getByRole('button', { name: 'Settings', exact: true }).click()
  await page.getByRole('dialog').getByRole('button', { name: 'Sign out' }).click()
}

/** Another tab of the same browser ends the session and signs in again. */
async function signedInAnew(page: Page, d: Daemon) {
  const tab = await page.context().newPage()
  await signIn(tab, d)
  await signOut(tab)
  await expect(tab).toHaveURL(`${d.origin}/sign-in`)
  await signIn(tab, d)
  await expect(tab.locator('[data-connection]')).toHaveAttribute('data-connection', 'connected')
  return tab
}

test('signing_out_while_not_connected_does_not_end_a_session_begun_since_in_another_tab', async ({ page, d }) => {
  const { answer, writes } = await asking(page, d)
  await signOut(page)
  const tab = await signedInAnew(page, d)
  answer()
  await expect(page.locator('[data-connection]')).toHaveAttribute('data-connection', 'connected')
  await settled(page)
  expect(writes).toEqual([])
  await expect(page.getByRole('dialog').getByRole('alert')).toContainText('the service does not answer')
  await tab.reload()
  await expect(tab.locator('[data-connection]')).toHaveAttribute('data-connection', 'connected')
})

test('an_intent_added_while_not_connected_is_not_made_in_a_session_begun_since_in_another_tab', async ({ page, d }) => {
  const { answer, writes, titles } = await asking(page, d)
  const dialog = await addIntent(page, 'Asked before the other session')
  await signedInAnew(page, d)
  answer()
  await expect(page.locator('[data-connection]')).toHaveAttribute('data-connection', 'connected')
  await settled(page)
  expect(await titles()).not.toContain('Asked before the other session')
  expect(writes).toEqual([])
  await expect(dialog.getByRole('alert')).toContainText('the service does not answer')
})

test('an_intent_added_while_not_connected_and_cancelled_is_not_made_when_connected_again', async ({ page, d }) => {
  const { answer, writes, titles } = await asking(page, d)
  const at = page.url()
  const dialog = await addIntent(page, 'Asked and cancelled')
  await dialog.getByRole('button', { name: 'Cancel' }).click()
  await expect(dialog).toHaveCount(0)
  answer()
  await expect(page.locator('[data-connection]')).toHaveAttribute('data-connection', 'connected')
  await settled(page)
  expect(await titles()).not.toContain('Asked and cancelled')
  expect(writes).toEqual([])
  await expect(page).toHaveURL(at)
})

test('another_build_is_said_when_only_the_question_after_a_silence_is_answered', async ({ page, d, net }) => {
  await gone(page, d, net)
  await page.route('**/api/session', r => r.fulfill({ status: 200, headers: { 'x-workriver-build': 'another' }, json: {} }))
  let streams = 0
  await page.route('**/api/changes', () => void streams++)
  await page.clock.resume()
  await expect(page.locator('[data-connection]')).toHaveAttribute('data-connection', 'updated')
  expect(streams).toBe(0)
})

test('messages_written_while_a_module_never_arrives_are_sent_once_each_when_connected_again', async ({ page, d, net }) => {
  // Only what the page names itself is loaded: each module it asks for later never arrives.
  const shell = await (await fetch(`${d.origin}/`)).text()
  await page.route('**/assets/*.js', r => (shell.includes(new URL(r.request().url()).pathname) ? r.continue() : undefined))
  await gone(page, d, net)
  const box = page.locator('[data-composer] [data-box]')
  for (const text of ['Written first', 'Written second']) {
    await box.fill(text)
    await box.press('ControlOrMeta+Enter')
  }
  await page.clock.resume()
  await expect(page.locator('[data-connection]')).toHaveAttribute('data-connection', 'connected')
  const { id } = await project(d, 'harbor')
  const written = async () => (await d.api.get<{ messages: { text: string }[] }>(`/api/chat?place=project:${id}&limit=200`)).messages.map(m => m.text).filter(x => x.startsWith('Written '))
  await expect.poll(written).toEqual(['Written first', 'Written second'])
})

test('a_session_that_ended_in_the_silence_brings_the_sign_in_form', async ({ page, d, net }) => {
  // A new password ends every session.
  await gone(page, d, net, async () => void (await pageClient(d.data, d.origin)))
  await page.clock.resume()
  await expect(page.locator('input[autocomplete=username]')).toBeVisible()
  await expect(page).toHaveURL(`${net.origin}/sign-in`)
})

test('a_module_first_used_after_the_reconnection_arrives', async ({ page, d, net }) => {
  await gone(page, d, net)
  await page.clock.resume()
  await expect(page.locator('[data-connection]')).toHaveAttribute('data-connection', 'connected')
  // Any the page has not loaded: a diagram's.
  const module = readdirSync(resolve(import.meta.dirname, '../dist/assets')).find(f => /^sequenceDiagram-.*\.js$/.test(f))!
  // Ends when it has arrived.
  await page.evaluate(async m => void (await import(m)), `/assets/${module}`)
})
