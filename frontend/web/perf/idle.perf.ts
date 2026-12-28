// Decision 148: the page left idle in WebKit uses at most 1% of one core. Nothing in progress,
// 120 s, the last 10 s measured: the CPU time of every process of Playwright's WebKit (its UI
// process and its web content, network and GPU processes, found by their path), read twice
// with `ps`, over the wall time between. Two controls beside it, in the same way: a blank page
// (the floor of the method) and a page that runs an animation (that the method sees work).
import { execFileSync } from 'node:child_process'
import { join } from 'node:path'
import { signIn } from '../e2e/daemon'
import { expect, test } from '@playwright/test'
import { codeLine, copied, makeRepository } from '../e2e/code'
import { fixedAgents } from '../e2e/fixtures'
import { idleShare, report, settledPage, target, yearData, yearRequired } from './measure'

test.skip(({ browserName }) => browserName !== 'webkit', 'decision 148 is WebKit’s')

/** No agent starts or stops in the run's copy of `small`: the pages are told of each. PERF_DATA is shared, and served as it is. */
const nothingRuns = (data: string) => {
  if (!process.env.PERF_DATA) execFileSync('sqlite3', [join(data, 'workriver.sqlite'), fixedAgents], { stdio: 'ignore' })
}

test('control: a blank page', async ({ page }) => {
  await page.goto('about:blank')
  const r = await idleShare(page)
  report({ item: 'idle CPU (decision 148): control, a blank page', browser: 'webkit', percent_of_one_core: r.share, ...r })
})

test('control: a page that animates', async ({ page }) => {
  await page.setContent('<div id="x" style="width:200px;height:200px;background:#58c"></div><script>let a=0;const f=()=>{a+=1;document.getElementById("x").style.transform=`rotate(${a}deg)`;requestAnimationFrame(f)};f()</script>')
  const r = await idleShare(page)
  report({ item: 'idle CPU (decision 148): control, an animation', browser: 'webkit', percent_of_one_core: r.share, ...r })
  expect(r.share).toBeGreaterThan(1)
})

test('the page left idle (level two, an intent picked)', async ({ page }) => {
  const t = await target(undefined, undefined, nothingRuns)
  try {
    await signIn(page, t.d)
    await page.locator('[data-level="one"] [data-project] .row-main').first().click()
    await page.locator('[data-level="two"] [data-intent] .row-main').first().click()
    await expect(page.locator('[data-level="two"] .picked')).toBeVisible()
    await settledPage(page)
    let requests = 0
    page.on('request', () => requests++)
    const r = await idleShare(page)
    report({ item: 'idle CPU (decision 148): the page', browser: 'webkit', data: t.data, percent_of_one_core: r.share, requests_while_idle: requests, ...r })
    test.skip(!yearData(), yearRequired)
    expect(r.share).toBeLessThanOrEqual(1)
  } finally {
    await t.stop()
  }
})

test('"needs you" left open with the sound and the notification on (its read runs hidden too)', async ({ page }) => {
  const t = await target(undefined, undefined, nothingRuns)
  try {
    await page.addInitScript(() => {
      localStorage.setItem('workriver.sound', '1')
      localStorage.setItem('workriver.notify', '1')
    })
    await signIn(page, t.d)
    await expect(page.locator('[data-level="one"]')).toBeVisible()
    await page.goto(`${new URL(page.url()).origin}/?right=needs`)
    await expect(page.locator('[data-needs]')).toBeVisible()
    await settledPage(page)
    let requests = 0
    page.on('request', () => requests++)
    const r = await idleShare(page)
    report({ item: 'idle CPU (decision 148): "needs you" open, sound and notification on', browser: 'webkit', data: t.data, percent_of_one_core: r.share, requests_while_idle: requests, ...r })
    test.skip(!yearData(), yearRequired)
    expect(r.share).toBeLessThanOrEqual(1)
  } finally {
    await t.stop()
  }
})

test('the code view left idle (a file alone, shown whole, lines picked)', async ({ page }) => {
  const t = await target(undefined, undefined, data => {
    nothingRuns(data)
    makeRepository(data)
  })
  try {
    // A repository made for one line at its place in the run's data (e2e/code.ts); kept for the next run.
    const c = codeLine(t.dir)
    await copied(t.d, c)
    await signIn(page, t.d)
    await expect(page.locator('[data-level="one"]')).toBeVisible()
    await page.goto(`${new URL(page.url()).origin}/p/${c.project}/i/${c.intent}?view=code`)
    await expect(page.locator('[data-diff-file]').first()).toBeVisible()
    await page.locator('[data-file-row="src/mid.ts"] button').first().click()
    await page.locator('[data-alone="src/mid.ts"] [data-whole="true"]').click()
    await page.locator('[data-line] [data-gutter]').nth(2).click()
    await expect(page.locator('[data-pick-actions]')).toBeVisible()
    await settledPage(page)
    let requests = 0
    page.on('request', () => requests++)
    const r = await idleShare(page)
    report({ item: 'idle CPU (decision 148): the code view', browser: 'webkit', data: t.data, percent_of_one_core: r.share, requests_while_idle: requests, ...r })
    expect(requests).toBe(0)
    test.skip(!yearData(), yearRequired)
    expect(r.share).toBeLessThanOrEqual(1)
  } finally {
    await t.stop()
  }
})
