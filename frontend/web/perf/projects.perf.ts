// A project's pages and the machines (page.md 6, P7): the merges and the to-dos are drawn whole
// as plain DOM; on the data's largest of each, the time from the address to every row drawn
// and item 12 (10 s of scrolling, no frame over 100 ms). The merges' reads for 1 and for 5
// intents under way, which must be as many; the manager view of a closed manager, from the
// address to its line. The closed agents' read, timed from the API. The machines page left idle
// with this machine's card open (decision 148, WebKit): its load is read every 15 s.
import { signIn } from '../e2e/daemon'
import { expect, test, type Page } from '@playwright/test'
import { idleShare, report, samples, settledPage, stats, target, yearData, yearRequired } from './measure'

let t: Awaited<ReturnType<typeof target>>
let merges: { id: string; count: number }
let todos: { id: string; count: number }
// Whether the data is the full year, judged before the daemon runs (its write-ahead log is not
// read by the immutable view `yearData` takes).
let fullYear = false

test.beforeAll(async () => {
  fullYear = yearData()
  t = await target()
  const ps = (await t.d.api.get('/api/projects')).items as { id: string }[]
  const counted = await Promise.all(
    ps.map(async p => ({
      id: p.id,
      merges: ((await t.d.api.get(`/api/projects/${p.id}/merges`)).items as unknown[]).length,
      todos: ((await t.d.api.get(`/api/projects/${p.id}/todos`)).items as unknown[]).length,
    })),
  )
  const most = (k: 'merges' | 'todos') => counted.sort((a, b) => b[k] - a[k]).map(p => ({ id: p.id, count: p[k] }))[0]!
  merges = most('merges')
  todos = most('todos')
})

test.afterAll(async () => t.stop())

async function open(page: Page, at: string, ready: string) {
  await signIn(page, t.d, { path: '/?perf=1' })
  await expect(page.locator('[data-level="one"] [data-project]').first()).toBeVisible({ timeout: 60_000 })
  const t0 = Date.now()
  await page.goto(`${t.d.origin}${at}`)
  await expect(page.locator(ready).first()).toBeVisible({ timeout: 60_000 })
  return Date.now() - t0
}

/** 10 s of scrolling `scroller` up and down, 24 px a frame; every frame's length. */
function scroll(page: Page, scroller: string) {
  return page.evaluate(async sel => {
    const el = document.querySelector<HTMLElement>(sel)!
    const range = el.scrollHeight - el.clientHeight
    const frames: number[] = []
    let last = performance.now()
    const end = last + 10_000
    let dir = 1
    await new Promise<void>(ok => {
      const step = (now: number) => {
        frames.push(now - last)
        last = now
        el.scrollTop += dir * 24
        if (el.scrollTop <= 0) dir = 1
        if (el.scrollTop >= range) dir = -1
        if (now < end) requestAnimationFrame(step)
        else ok()
      }
      requestAnimationFrame(step)
    })
    const rest = frames.slice(1)
    return { range, rows: el.querySelectorAll('li').length, frames: frames.length, max: Math.max(...rest), over25: rest.filter(f => f > 25).length, over100: rest.filter(f => f > 100).length }
  }, scroller)
}

test('the merges: address → every request drawn; item 12', async ({ page, browserName }) => {
  await page.addInitScript(() => {
    const w = window as unknown as { longTasks: number[] }
    w.longTasks = []
    new PerformanceObserver(l => w.longTasks.push(...l.getEntries().map(e => Math.round(e.duration)))).observe({ type: 'longtask', buffered: true })
  })
  const ms = await open(page, `/p/${merges.id}?view=merges`, '[data-merge]')
  await expect(page.locator('[data-merge]')).toHaveCount(merges.count)
  // Where the time went: the page's reads after the address, and its long tasks.
  const where = await page.evaluate(() => ({
    reads: performance
      .getEntriesByType('resource')
      .filter(e => e.name.includes('/api/'))
      .map(e => `${new URL(e.name).pathname}${new URL(e.name).search} ${Math.round(e.startTime)}+${Math.round(e.duration)}`),
    long_tasks: (window as unknown as { longTasks: number[] }).longTasks,
  }))
  report({ item: 'the merges: where the first draw went', browser: browserName, ...where })
  const r = await scroll(page, '[data-merges]')
  report({ item: '12 on the merges (10 s of scrolling), drawn whole', browser: browserName, data: t.data, requests: merges.count, first_drawn_ms: ms, ...r })
  test.skip(!fullYear, yearRequired)
  expect(r.over100).toBe(0)
})

test('the to-dos: address → every to-do drawn; item 12', async ({ page, browserName }) => {
  const ms = await open(page, `/p/${todos.id}?view=todos`, '[data-open-todos] > li')
  await expect(page.locator('[data-open-todos] > li')).toHaveCount(todos.count)
  const scroller = await page.locator('[data-todos]').evaluate(el => {
    // The element that scrolls: the list's nearest ancestor whose content overflows.
    let e: HTMLElement | null = el as HTMLElement
    while (e && !(e.scrollHeight > e.clientHeight && getComputedStyle(e).overflowY !== 'visible')) e = e.parentElement
    e?.setAttribute('data-perf-scroller', '')
    return e !== null
  })
  expect(scroller, 'the to-dos scroll').toBe(true)
  const r = await scroll(page, '[data-perf-scroller]')
  report({ item: '12 on the to-dos (10 s of scrolling), drawn whole', browser: browserName, data: t.data, todos: todos.count, first_drawn_ms: ms, ...r })
  test.skip(!fullYear, yearRequired)
  expect(r.over100).toBe(0)
})

/** The page's reads after the address, each as path and start+duration. */
const reads = (page: Page) =>
  page.evaluate(() =>
    performance
      .getEntriesByType('resource')
      .filter(e => e.name.includes('/api/'))
      .map(e => `${new URL(e.name).pathname}${new URL(e.name).search} ${Math.round(e.startTime)}+${Math.round(e.duration)}`),
  )

// The merges of a project with 1 and with 5 intents under way: the page's reads after the
// address, which must not grow with the intents (#5 P2-3). Its projects are the ones the data
// has with exactly those counts; the run says so when it has none.
for (const under of [1, 5]) {
  test(`the merges' reads with ${under} intent(s) under way (no tier)`, async ({ page, browserName }) => {
    const ps = (await t.d.api.get('/api/projects')).items as { id: string; under_way: number }[]
    const p = ps.find(x => x.under_way === under)
    test.skip(p === undefined, `no project with ${under} intent(s) under way in this data`)
    const count = ((await t.d.api.get(`/api/projects/${p!.id}/merges`)).items as unknown[]).length
    const ms = await open(page, `/p/${p!.id}?view=merges`, '[data-merge]')
    await expect(page.locator('[data-merge]')).toHaveCount(count)
    await page.waitForTimeout(1_000)
    const all = await reads(page)
    const own = all.filter(r => /\/merges|\/intents|\/sidebar/.test(r))
    report({ item: `the merges' reads with ${under} intent(s) under way`, browser: browserName, data: t.data, requests: count, first_drawn_ms: ms, page_reads: all.length, merges_view_reads: own.length, reads: all })
  })
}

// The manager view of a project whose manager is closed: from the address to its line drawn,
// and the reads it made.
test('the manager view, its manager closed (no tier)', async ({ page, browserName }) => {
  const ps = (await t.d.api.get('/api/projects')).items as { id: string }[]
  let closed: string | undefined
  for (const p of ps) {
    const shut = (await t.d.api.get(`/api/agents?project=${p.id}&state=closed`)).items as { role: string; intent: string | null }[]
    if (shut.some(a => a.role === 'manager' && a.intent === null)) closed = p.id
  }
  test.skip(closed === undefined, 'no project whose manager is closed in this data')
  const ms = await open(page, `/p/${closed}?view=manager`, '[data-manager=""]')
  await page.waitForTimeout(1_000)
  report({ item: 'the manager view, its manager closed', browser: browserName, data: t.data, first_drawn_ms: ms, reads: await reads(page) })
})

test("the manager view's read of the project's closed agents (no tier)", async ({ browserName }) => {
  test.skip(browserName !== 'chromium', 'a read of the service: once')
  const ps = (await t.d.api.get('/api/projects')).items as { id: string }[]
  let most = { id: '', count: -1 }
  for (const p of ps) {
    const n = ((await t.d.api.get(`/api/agents?project=${p.id}&state=closed`)).items as unknown[]).length
    if (n > most.count) most = { id: p.id, count: n }
  }
  const xs = await samples(20, async () => {
    const t0 = performance.now()
    await t.d.api.get(`/api/agents?project=${most.id}&state=closed`)
    return performance.now() - t0
  })
  report({ item: "the manager view: the project's closed agents read (GET /api/agents?state=closed)", data: t.data, agents: most.count, ms: stats(xs) })
})

test('idle CPU on the machines page, this card open (decision 148, WebKit)', async ({ page, browserName }) => {
  test.skip(browserName !== 'webkit', 'decision 148 is WebKit’s')
  await open(page, '/machines', '[data-load] h3')
  await settledPage(page)
  let requests = 0
  page.on('request', () => requests++)
  const r = await idleShare(page)
  report({ item: 'idle CPU (decision 148): the machines page, a card open', browser: 'webkit', data: t.data, percent_of_one_core: r.share, requests_while_idle: requests, ...r })
  test.skip(!fullYear, yearRequired)
  expect(r.share).toBeLessThanOrEqual(1)
})

test("the merges page's four reads, each timed (no tier)", async ({ browserName }) => {
  test.skip(browserName !== 'chromium', 'reads of the service: once')
  const reads: [string, string][] = [
    ['merges', `/api/projects/${merges.id}/merges`],
    ['sidebar', `/api/projects/${merges.id}/sidebar`],
    ['ended intents', `/api/projects/${merges.id}/intents?state=ended`],
    ['project', `/api/projects/${merges.id}`],
  ]
  for (const [what, path] of reads) {
    const xs = await samples(10, async () => {
      const t0 = performance.now()
      await t.d.api.get(path)
      return performance.now() - t0
    })
    report({ item: `the merges page's read: ${what}`, data: t.data, ms: stats(xs) })
  }
})
