// The page's rules, each held in one place of src/next/api or app so that every view and action
// gets it (the review of the shell and the left column):
// (L) a view shows the answer to its latest request, and nothing happens for a view that closed;
// (F) a failed or refused read is a frame, never stale content and never an empty page;
// (A) every action is one at a time and shows its refusal in place;
// (N) absent is drawn as nothing (rule 1);
// (S) the session; (H) history; (C) picked is ink on every switch.
import { enter, expect, fixedTest, pick, rewrite, row, settled, test } from './fixtures'
import { project, signIn } from './daemon'

// --- (L) the latest answer wins ---

fixedTest('go to shows the answer of its present opening, never an older one', async ({ page, d }) => {
  await signIn(page, d)
  await expect(page.locator('[data-project="harbor"]')).toBeVisible()
  await settled(page)
  let i = 0
  let release!: () => void
  let started!: () => void
  const hold = new Promise<void>(ok => (release = ok))
  const begun = new Promise<void>(ok => (started = ok))
  // Both answers are made by the test from one list, read once here: the stub reaches no
  // service, so what the page shows depends on the order of the answers alone.
  const list = await d.api.get<{ items: { title: string }[] }>('/api/projects')
  await page.route('**/api/projects', async r => {
    const k = ++i
    const body = structuredClone(list)
    body.items[0].title = k === 1 ? 'First read' : 'Second read'
    if (k === 1) {
      started()
      await hold
    }
    await r.fulfill({ json: body })
  })
  try {
    await page.keyboard.press('ControlOrMeta+k')
    await begun
    await page.keyboard.press('Escape')
    await page.keyboard.press('ControlOrMeta+k')
    const dialog = page.getByRole('dialog')
    await expect(dialog).toContainText('Second read')
    release()
    await page.waitForTimeout(300)
    await expect(dialog).toContainText('Second read')
    await expect(dialog).not.toContainText('First read')
  } finally {
    release()
  }
})

// --- (F) a failed read is a frame ---

test('a re-read answered 404 replaces what was shown with the frame', async ({ page, d }) => {
  await enter(page, d, 'harbor')
  await pick(page, 'i13')
  await settled(page)
  const p = await project(d, 'harbor')
  const id = p.intent(13).id
  await page.route(`**/api/intents/${id}`, r => r.fulfill({ status: 404, json: { refused: { kind: 'missing', code: 'work.missing', params: {}, message: 'missing' } } }))
  const response = page.waitForResponse(r => r.url().endsWith(`/api/intents/${id}`) && r.status() === 404)
  expect((await d.api.post(`/api/intents/${id}/edit`, { title: 'changed fixture' })).status).toBe(200)
  await response
  await expect(row(page, 'i13')).toContainText('changed fixture')
  await expect(page.getByRole('main').locator('[data-not-here]')).toBeVisible()
  await expect(page.getByRole('main')).not.toContainText('Speed up the cache')
})

test('a damaged saved layout is ignored: the shell opens with its defaults', async ({ page, d }) => {
  await enter(page, d, 'harbor')
  const errors: string[] = []
  page.on('pageerror', e => errors.push(String(e)))
  for (const kept of ['{', 'null', '"left"', '[1]']) {
    await page.evaluate(v => localStorage.setItem('workriver.next.folds', v), kept)
    await page.reload()
    // What the document left behind reports as it goes (WebKit: its reads cut off) is not the
    // new one's: only the errors after the new document loaded count.
    errors.length = 0
    await expect(page.locator('[data-level]')).toBeVisible()
    await settled(page)
    expect(errors, kept).toEqual([])
  }
})

test('the picked intent row shows its failed read with a way to try again', async ({ page, d }) => {
  await enter(page, d, 'harbor')
  // The agent's reads are refused until Try again is clicked, the click marked where the page
  // sees it first: a read a notice asks for before it (the daemon starts its agents again as it
  // starts) is refused too, so the alert stays until the click lands, and what reads after it
  // is answered.
  await page.evaluate(() => document.addEventListener('click', e => (e.target as Element).closest('[role="alert"]') && ((window as { tried?: boolean }).tried = true), true))
  await page.route('**/api/agents/*', async r =>
    (await page.evaluate(() => (window as { tried?: boolean }).tried === true))
      ? r.continue()
      : r.fulfill({ status: 503, json: { refused: { kind: 'fault', code: 'test.fault', params: {}, message: 'fixture fault' } } }),
  )
  await pick(page, 'i13')
  const alert = row(page, 'i13').getByRole('alert')
  await expect(alert).toContainText('fixture fault')
  await alert.getByRole('button', { name: 'Try again' }).click()
  await expect(row(page, 'i13').getByRole('alert')).toHaveCount(0)
  await expect(row(page, 'i13')).toContainText('teamlead')
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

// --- (A) one action at a time, its refusal in place ---

test.describe('a team whose start failed', () => {
  test.use({ seeded: { profile: 'small', options: { edit: "update team set state='failed', fail_reason='fixture' where intent_id=(select id from intent where no=14 and project_id=(select id from project where title='harbor'));" } } })
  test('W13: a double click sends one request, and its refusal shows on the row', async ({ page, d }) => {
    await enter(page, d, 'harbor')
    await pick(page, 'i14')
    let n = 0
    let release!: () => void
    const hold = new Promise<void>(ok => (release = ok))
    await page.route('**/start-again', async r => {
      n++
      await hold
      await r.fulfill({ status: 422, json: { refused: { kind: 'invalid', code: 'test.refused', params: {}, message: 'fixture refusal' } } })
    })
    try {
      await row(page, 'i14').locator('[data-act=start_again]').dblclick()
      await page.waitForTimeout(300)
      expect(n).toBe(1)
    } finally {
      release()
    }
    await expect(row(page, 'i14').getByRole('alert')).toContainText('fixture refusal')
    expect(n).toBe(1)
  })
})

test("W11: the service's refusal shows on the moved row", async ({ page, d }) => {
  await enter(page, d, 'harbor')
  await pick(page, 'i12')
  await page.route('**/rank', r => r.fulfill({ status: 422, json: { refused: { kind: 'invalid', code: 'rank.test', params: {}, message: 'rank failed' } } }))
  const response = page.waitForResponse(r => r.url().endsWith('/rank'))
  await row(page, 'i12').locator('.row-main').press('Alt+ArrowDown')
  expect((await response).status()).toBe(422)
  await expect(row(page, 'i12').getByRole('alert')).toContainText('rank failed')
})

// --- (N) absent is nothing ---

test('an omitted repositories part draws no repositories at all', async ({ page, d }) => {
  const p = await project(d, 'harbor')
  await page.route(`**/api/projects/${p.id}`, r => rewrite(r, b => void delete b.repositories))
  await enter(page, d, 'harbor')
  await page.getByRole('button', { name: 'Project menu' }).click()
  await page.getByRole('button', { name: 'Project settings' }).click()
  await expect(page.getByRole('dialog').getByRole('region', { name: 'General' })).toBeVisible()
  await expect(page.getByText('No repository yet.')).toHaveCount(0)
  await expect(page.getByRole('region', { name: 'Repositories' })).toHaveCount(0)
  // The daemon ends before the page: a read still on its way is not this test's.
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

// --- (S) the session ---

test('old_fragment_never_signs_in', async ({ page, d }) => {
  const sent: string[] = []
  page.on('request', r => { if (r.url().endsWith('/api/sign-in')) sent.push(r.method()) })
  await page.goto(d.origin + '/sign-in#code=' + 'a'.repeat(64))
  await expect(page.getByLabel('Password', { exact: true })).toBeVisible()
  for (const hash of ['#code=' + 'b'.repeat(64), '#section']) {
    await page.evaluate(next => new Promise<void>(resolve => {
      window.addEventListener('hashchange', () => resolve(), { once: true })
      location.hash = next
    }), hash)
    // once: the page has heard of it, and leaves it.
    expect(new URL(page.url()).hash).toBe(hash)
  }
  expect(sent).toEqual([])
})

test('a network error clears the password and keeps the name', async ({ page, d }) => {
  await page.route('**/api/sign-in', r => r.abort())
  await page.goto(d.origin + '/sign-in')
  const password = page.getByLabel('Password', { exact: true })
  await page.getByLabel('Account name').fill('case')
  await password.fill('synthetic example')
  await password.press('Enter')
  await expect(page.getByRole('alert')).toContainText('Could not reach workriver')
  await expect(password).toHaveValue('')
  await expect(page.getByLabel('Account name')).toHaveValue('case')
})

test('sign out ends the session at the daemon and in this browser, then shows the sign-in page', async ({ page, d }) => {
  await signIn(page, d)
  await expect(page.locator('[data-project="harbor"]')).toBeVisible()
  await page.getByRole('button', { name: 'Settings' }).click()
  // The old token is kept by the test only to ask the daemon about it; it is never printed.
  await page.evaluate(() => ((window as unknown as { kept: string | null }).kept = localStorage.getItem('workriver.session')))
  // once: the token kept just above.
  const kept = await page.evaluate(() => (window as unknown as { kept: string | null }).kept)
  await page.getByRole('dialog').getByRole('button', { name: 'Sign out' }).click()
  // A concurrent read can also send the browser to sign-in. Check where it arrived.
  await expect(page).toHaveURL(`${d.origin}/sign-in`)
  await expect(page.getByLabel('Account name')).toBeVisible()
  await expect.poll(() => page.evaluate(() => localStorage.getItem('workriver.session') === null)).toBe(true)
  const status = (await fetch(`${d.origin}/api/projects`, { headers: { authorization: `Bearer ${kept}` } })).status
  expect(status).toBe(401)
})

test('native_submit_sends_nothing', async ({ page, d }) => {
  await page.goto(d.origin + '/sign-in')
  await page.getByLabel('Account name').fill('case')
  await page.getByLabel('Password', { exact: true }).fill('synthetic example')
  const sent: string[] = []
  page.on('request', r => { if (r.isNavigationRequest() || r.url().includes('/api/')) sent.push(r.method()) })
  // once: what the act itself gave.
  const rule = await page.evaluate(() => new Promise<string>(resolve => {
    document.addEventListener('securitypolicyviolation', e => resolve(e.violatedDirective), { once: true })
    document.querySelector('form')!.submit()
  }))
  expect(rule).toContain('form-action')
  expect(sent).toEqual([])
})

// --- (H) history ---

test('a project whose intents all ended still shows its ended fold', async ({ page, d }) => {
  const p = await project(d, 'harbor')
  for (const i of p.intents) expect((await d.api.post(`/api/intents/${i.id}/abandon`, {})).status).toBe(200)
  await enter(page, d, 'harbor')
  await expect(page.getByText('No intent under way.')).toBeVisible()
  await page.getByRole('button', { name: /ended/i }).click()
  await expect(page.locator('[data-ended] [data-intent]').first()).toBeVisible()
})

test('the ended intents: read whole, read again by a notice; one that fails keeps them, and the strip says so', async ({ page, d }) => {
  const p = await project(d, 'harbor')
  const history = await d.api.get(`/api/projects/${p.id}/intents?state=ended`)
  expect(history.items.length).toBeGreaterThan(1)
  let reads = 0
  let refuse = false
  await page.route('**/intents?state=ended*', async r => {
    reads++
    if (refuse) return r.fulfill({ status: 503, json: { refused: { kind: 'fault', code: 'test.fault', params: {}, message: 'fixture fault' } } })
    await r.continue()
  })
  await enter(page, d, 'harbor')
  await page.getByRole('button', { name: /ended/i }).click()
  await expect(page.locator('[data-ended] [data-intent]')).toHaveCount(history.items.length)
  expect(reads).toBe(1)
  // A notice for the project reads the list again.
  const before = reads
  expect((await d.api.post(`/api/intents/${p.intent(13).id}/edit`, { title: 'changed fixture' })).status).toBe(200)
  await expect.poll(() => reads).toBeGreaterThan(before)
  await expect(page.locator('[data-ended] [data-intent]')).toHaveCount(history.items.length)
  // A read that fails keeps what is shown (page.md 11); the strip at the foot says it, with a retry.
  refuse = true
  expect((await d.api.post(`/api/intents/${p.intent(13).id}/edit`, { title: 'changed again' })).status).toBe(200)
  const strip = page.locator('[data-connection]')
  await expect(strip).toContainText('fixture fault')
  await expect(page.locator('[data-ended]').getByRole('alert')).toHaveCount(0)
  await expect(page.locator('[data-ended] [data-intent]')).toHaveCount(history.items.length)
  refuse = false
  await strip.getByRole('button', { name: 'Try again' }).click()
  await expect(strip).toHaveAttribute('data-connection', 'connected')
  await expect(page.locator('[data-ended] [data-intent]')).toHaveCount(history.items.length)
})

test('an address two attempts back still leads to the present attempt', async ({ page, d }) => {
  const h = await project(d, 'harbor')
  const old = h.intent(13).id
  const second = await d.api.post(`/api/intents/${old}/supersede`, { title: 'second attempt', goal: 'fixture goal' })
  expect(second.status).toBe(200)
  const third = await d.api.post(`/api/intents/${second.body.intent.id}/supersede`, { title: 'third attempt', goal: 'fixture goal' })
  expect(third.status).toBe(200)
  await signIn(page, d)
  await page.goto(`${d.origin}/p/${h.id}/i/${old}`)
  await expect(page.getByRole('main')).toContainText('Speed up the cache')
  const earlier = page.locator('[data-earlier]')
  await expect(earlier).toBeVisible()
  await earlier.getByRole('button').click()
  await expect(page).toHaveURL(new RegExp(`/i/${third.body.intent.id}`))
  await expect(page.getByRole('main')).toContainText('third attempt')
})

// --- the columns ---

test('a mismatched address shows "not here" in every column', async ({ page, d }) => {
  await enter(page, d, 'harbor')
  const h = await project(d, 'harbor')
  const l = await project(d, 'lantern')
  await page.goto(`${d.origin}/p/${l.id}/i/${h.intent(13).id}`)
  await expect(page.getByRole('main').locator('[data-not-here]')).toBeVisible()
  await expect(page.locator('[data-conversation-title]')).not.toContainText('Speed up the cache')
  await expect(page.locator('[data-conversation-title] [data-not-here]')).toBeVisible()
})

test('opening the machines keeps the conversation picked', async ({ page, d }) => {
  await enter(page, d, 'harbor')
  await pick(page, 'i13')
  await expect(page.locator('[data-conversation-title]')).toContainText('Speed up the cache')
  // Its name carries the machines whose sign-in expired, when there are any (page.md 4).
  await page.getByRole('button', { name: /^Machines( · \d+ sign-ins? expired)?$/ }).click()
  await expect(page.getByRole('main')).toContainText('Machines')
  await expect(page.locator('[data-conversation-title]')).toContainText('Speed up the cache')
})

test('medium: the key opens and folds the strip', async ({ page, d }) => {
  await page.setViewportSize({ width: 1100, height: 800 })
  await signIn(page, d)
  const strip = page.getByRole('button', { name: 'Open the projects' })
  await expect(strip).toHaveAttribute('aria-expanded', 'false')
  await page.keyboard.press('ControlOrMeta+b')
  await expect(strip).toHaveAttribute('aria-expanded', 'true')
  await expect(page.locator('[data-level="one"]')).toBeVisible()
  await page.keyboard.press('ControlOrMeta+b')
  await expect(strip).toHaveAttribute('aria-expanded', 'false')
  await expect(page.locator('[data-level]')).toHaveCount(0)
})

// --- (C) picked is ink on every switch, as rendered ---

/** The rendered colours of every picked choice on screen (a tab, the narrow bar's place), and
 *  the page's ink and violet, as the browser computes them. */
async function pickedColours(page: import('@playwright/test').Page) {
  return page.evaluate(() => {
    const probe = (v: string) => {
      const p = document.createElement('span')
      p.style.color = `var(${v})`
      document.querySelector('.next-page')!.appendChild(p)
      const c = getComputedStyle(p).color
      p.remove()
      return c
    }
    const ink = probe('--ink')
    const you = probe('--you')
    return [...document.querySelectorAll('[role="tab"][aria-selected="true"], nav [aria-current="page"]')].map(el => {
      const s = getComputedStyle(el)
      return { what: el.textContent, color: s.color, marks: [s.borderBottomColor, s.boxShadow, s.backgroundColor].join(' | '), ink, you }
    })
  })
}

async function expectInk(page: import('@playwright/test').Page, count: number) {
  await expect(async () => {
    const all = await pickedColours(page)
    expect(all.map(c => c.what)).toHaveLength(count)
    for (const c of all) {
      expect(c.ink).not.toBe(c.you)
      expect(c.color, `${c.what}: its text is the ink`).toBe(c.ink)
      expect(c.marks, `${c.what}: no mark of it is violet`).not.toContain(c.you)
    }
  }).toPass()
}

test('every switch draws its picked choice in ink, never violet: wide', async ({ page, d }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await enter(page, d, 'harbor')
  await pick(page, 'i13')
  await expectInk(page, 2)
})

test('every switch draws its picked choice in ink, never violet: medium', async ({ page, d }) => {
  await page.setViewportSize({ width: 1100, height: 900 })
  await signIn(page, d)
  await page.getByRole('button', { name: 'Open the projects' }).click()
  await page.locator('[data-level="one"] [data-project="harbor"] .row-main').click()
  await page.getByRole('button', { name: 'Open the projects' }).click()
  await page.locator('[data-level="two"] [data-intent="i13"] .row-main').click()
  await expect(page.getByRole('main')).toContainText('Speed up the cache')
  await expectInk(page, 2)
})

test('every switch draws its picked choice in ink, never violet: narrow', async ({ page, d }) => {
  await page.setViewportSize({ width: 600, height: 900 })
  await signIn(page, d)
  const bar = page.getByRole('navigation', { name: 'Places' })
  await bar.getByRole('button', { name: 'Projects' }).click()
  await expectInk(page, 1)
  await page.locator('[data-level="one"] [data-project="harbor"] .row-main').click()
  await page.locator('[data-level="two"] [data-intent="i13"] .row-main').click()
  await expect(bar.locator('[aria-current="page"]')).toHaveText('Work')
  await expectInk(page, 2)
  await bar.getByRole('button', { name: 'Conversation' }).click()
  await expectInk(page, 2)
})
