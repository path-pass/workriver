// The page's rules, each held in one place of src/next/api or app so that every view and action
// gets it (the review of the shell and the left column):
// (L) a view shows the answer to its latest request, and nothing happens for a view that closed;
// (F) a failed or refused read is a frame, never stale content and never an empty page;
// (A) every action is one at a time and shows its refusal in place;
// (N) absent is drawn as nothing (rule 1);
// (S) the session; (H) history; (C) picked is ink on every switch.
import { choose, enter, expect, pick, rewrite, row, settled, test } from './fixtures'
import { project, signIn } from './daemon'

// --- (L) the latest answer wins ---

test('W4: one change at a time per machine, and the select and the mode say the same', async ({ page, d }) => {
  await enter(page, d, 'harbor')
  await page.getByRole('button', { name: 'Project settings' }).click()
  const desk = page.locator('[data-machine-mode="desk"]')
  let release!: () => void
  const hold = new Promise<void>(ok => (release = ok))
  let posts = 0
  await page.route('**/machines/*/approvals', async r => {
    posts++
    if (r.request().postDataJSON().approvals !== 'auto') return r.continue()
    const res = await r.fetch()
    await hold
    await r.fulfill({ response: res })
  })
  try {
    await choose(desk, page, 'desk', 'Automatic')
    // While the first is on its way, the choice cannot be changed: no second request.
    await expect(desk.getByRole('combobox')).toBeDisabled()
    expect(posts).toBe(1)
  } finally {
    release()
  }
  await expect(desk).toContainText('now: Automatic')
  await expect(desk.getByRole('combobox')).toHaveText('Automatic')
  // A refused change goes back to the last one the service confirmed.
  await page.unroute('**/machines/*/approvals')
  await page.route('**/machines/*/approvals', r => r.fulfill({ status: 422, json: { refused: { kind: 'invalid', code: 'test.refused', params: {}, message: 'fixture refusal' } } }))
  await choose(desk, page, 'desk', 'Ask me')
  await expect(desk.getByRole('alert')).toContainText('fixture refusal')
  await expect(desk.getByRole('combobox')).toHaveText('Automatic')
  await expect(desk).toContainText('now: Automatic')
})

test('go to shows the answer of its present opening, never an older one', async ({ page, d }) => {
  await signIn(page, d)
  await expect(page.locator('[data-project="harbor"]')).toBeVisible()
  await settled(page)
  let i = 0
  let release!: () => void
  let started!: () => void
  const hold = new Promise<void>(ok => (release = ok))
  const begun = new Promise<void>(ok => (started = ok))
  await page.route('**/api/projects', async r => {
    const res = await r.fetch()
    const body = await res.json()
    const k = ++i
    body.items[0].title = k === 1 ? 'First read' : 'Second read'
    if (k === 1) {
      started()
      await hold
    }
    await r.fulfill({ response: res, json: body })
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
  let refuse = true
  await page.route('**/api/agents/*', r => (refuse ? r.fulfill({ status: 503, json: { refused: { kind: 'fault', code: 'test.fault', params: {}, message: 'fixture fault' } } }) : r.continue()))
  await pick(page, 'i13')
  const alert = row(page, 'i13').getByRole('alert')
  await expect(alert).toContainText('fixture fault')
  refuse = false
  await alert.getByRole('button', { name: 'Try again' }).click()
  await expect(row(page, 'i13').getByRole('alert')).toHaveCount(0)
  await expect(row(page, 'i13')).toContainText('teamlead')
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
      await row(page, 'i14').locator('[data-act=startAgain]').dblclick()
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
  await page.getByRole('button', { name: 'Project settings' }).click()
  await expect(page.getByRole('dialog').getByRole('region', { name: 'General' })).toBeVisible()
  await expect(page.getByText('No repository yet.')).toHaveCount(0)
  await expect(page.getByRole('region', { name: 'Repositories' })).toHaveCount(0)
  // The daemon ends before the page: a read still on its way is not this test's.
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

// --- (S) the session ---

test('a fresh sign-in code in an already open tab is exchanged once and taken out of the address', async ({ page, d }) => {
  await signIn(page, d)
  await expect(page.locator('[data-project="harbor"]')).toBeVisible()
  // At the path the link names (no place picked yet): the link changes only the fragment.
  expect(new URL(page.url()).pathname).toBe('/')
  const before = await page.evaluate(() => localStorage.getItem('workriver.session'))
  let exchanges = 0
  page.on('request', r => {
    if (r.url().endsWith('/api/sign-in')) exchanges++
  })
  await page.evaluate(link => location.assign(link), d.code())
  await expect.poll(() => page.evaluate(() => location.hash)).toBe('')
  await expect.poll(() => exchanges).toBe(1)
  // Return only booleans: neither session is printed.
  await expect.poll(() => page.evaluate(b => { const now = localStorage.getItem('workriver.session'); return now !== null && now !== b }, before)).toBe(true)
  await expect(page.locator('[data-level]')).toBeVisible()
  await page.waitForTimeout(300)
  expect(exchanges).toBe(1)
})

test('an exchange that gets no answer shows the sign-in page with the reason and a retry', async ({ page, d }) => {
  const errors: string[] = []
  page.on('pageerror', e => errors.push(String(e)))
  await page.route('**/api/sign-in', r => r.abort())
  await page.goto(d.code())
  await expect(page.getByRole('alert')).toContainText('could not reach workriver')
  expect(await page.evaluate(() => location.hash)).toBe('')
  await page.unroute('**/api/sign-in')
  await page.getByRole('button', { name: 'Try again' }).click()
  await expect(page.locator('[data-project="harbor"]')).toBeVisible()
  expect(errors).toEqual([])
})

test('sign out ends the session at the daemon and in this browser, then shows the sign-in page', async ({ page, d }) => {
  await signIn(page, d)
  await expect(page.locator('[data-project="harbor"]')).toBeVisible()
  await page.getByRole('button', { name: 'Settings' }).click()
  // The old token is kept by the test only to ask the daemon about it; it is never printed.
  await page.evaluate(() => ((window as unknown as { kept: string | null }).kept = localStorage.getItem('workriver.session')))
  const kept = await page.evaluate(() => (window as unknown as { kept: string | null }).kept)
  await page.getByRole('dialog').getByRole('button', { name: 'Sign out' }).click()
  await page.waitForURL(u => u.pathname === '/sign-in')
  await expect(page.getByText('workriver open')).toBeVisible()
  expect(await page.evaluate(() => localStorage.getItem('workriver.session'))).toBeNull()
  const status = (await fetch(`${d.origin}/api/projects`, { headers: { authorization: `Bearer ${kept}` } })).status
  expect(status).toBe(401)
})

test('the sign-in page says how long a code lasts: one minute', async ({ page, d }) => {
  await page.goto(`${d.origin}/sign-in`)
  await expect(page.getByRole('main')).toContainText('60 seconds')
  await expect(page.getByRole('main')).not.toContainText('five minutes')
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

test('more history: one request at a time, no row twice, read again by a notice, its refusal in place', async ({ page, d }) => {
  const p = await project(d, 'harbor')
  const history = await d.api.get(`/api/projects/${p.id}/intents?state=ended`)
  expect(history.items.length).toBeGreaterThan(1)
  let later = 0
  let refuse = false
  let release!: () => void
  const hold = new Promise<void>(ok => (release = ok))
  await page.route('**/intents?state=ended*', async r => {
    if (new URL(r.request().url()).searchParams.has('after')) {
      later++
      await hold
      if (refuse) return r.fulfill({ status: 503, json: { refused: { kind: 'fault', code: 'test.fault', params: {}, message: 'fixture fault' } } })
      await r.fulfill({ json: { items: history.items.slice(1, 2) } })
    } else await r.fulfill({ json: { items: history.items.slice(0, 1), next: 'made-up-page' } })
  })
  await enter(page, d, 'harbor')
  await page.getByRole('button', { name: /ended/i }).click()
  try {
    await page.locator('[data-ended] button', { hasText: 'More' }).dblclick()
    await page.waitForTimeout(300)
    expect(later).toBe(1)
  } finally {
    release()
  }
  await expect(page.locator('[data-ended] [data-intent]')).toHaveCount(2)
  // A notice for the project reads the pages shown again, the later one too.
  const before = later
  expect((await d.api.post(`/api/intents/${p.intent(13).id}/edit`, { title: 'changed fixture' })).status).toBe(200)
  await expect.poll(() => later).toBeGreaterThan(before)
  await expect(page.locator('[data-ended] [data-intent]')).toHaveCount(2)
  // A refused page shows in place, with a retry.
  refuse = true
  expect((await d.api.post(`/api/intents/${p.intent(13).id}/edit`, { title: 'changed again' })).status).toBe(200)
  await expect(page.locator('[data-ended]').getByRole('alert')).toContainText('fixture fault')
  refuse = false
  await page.locator('[data-ended]').getByRole('button', { name: 'Try again' }).click()
  await expect(page.locator('[data-ended]').getByRole('alert')).toHaveCount(0)
  await expect(page.locator('[data-ended] [data-intent]')).toHaveCount(2)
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
  await page.getByRole('button', { name: 'Machines', exact: true }).click()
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
  const all = await pickedColours(page)
  expect(all.map(c => c.what)).toHaveLength(count)
  for (const c of all) {
    expect(c.ink).not.toBe(c.you)
    expect(c.color, `${c.what}: its text is the ink`).toBe(c.ink)
    expect(c.marks, `${c.what}: no mark of it is violet`).not.toContain(c.you)
  }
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
