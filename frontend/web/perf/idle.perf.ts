// Decision 148: the page left idle in WebKit uses at most 1% of one core. Nothing in progress,
// 120 s, the last 10 s measured: the CPU time of every process of Playwright's WebKit (its UI
// process and its web content, network and GPU processes, found by their path), read twice
// with `ps`, over the wall time between. Two controls beside it, in the same way: a blank page
// (the floor of the method) and a page that runs an animation (that the method sees work).
import { execFileSync } from 'node:child_process'
import { expect, test, type Page } from '@playwright/test'
import { report, settledPage, target } from './measure'

test.skip(({ browserName }) => browserName !== 'webkit', 'decision 148 is WebKit’s')

const IDLE_MS = 120_000
const WINDOW_MS = 10_000

/** CPU seconds used so far by every WebKit process of Playwright's. */
function webkitCpu(): number {
  const out = execFileSync('ps', ['-Ao', 'time=,command='], { encoding: 'utf8' })
  let sum = 0
  for (const line of out.split('\n')) {
    if (!/pw-browsers\/webkit/.test(line)) continue
    const m = /^\s*(?:(\d+)-)?(?:(\d+):)?(\d+):(\d+(?:\.\d+)?)\s/.exec(line)
    if (!m) continue
    const [, days, hours, mins, secs] = m
    sum += Number(days ?? 0) * 86400 + Number(hours ?? 0) * 3600 + Number(mins) * 60 + Number(secs)
  }
  return sum
}

async function idleShare(page: Page): Promise<{ share: number; cpu_s: number; wall_s: number }> {
  await page.waitForTimeout(IDLE_MS - WINDOW_MS)
  const c0 = webkitCpu()
  const t0 = Date.now()
  await page.waitForTimeout(WINDOW_MS)
  const c1 = webkitCpu()
  const wall = (Date.now() - t0) / 1000
  return { share: Math.round(((c1 - c0) / wall) * 10000) / 100, cpu_s: Math.round((c1 - c0) * 1000) / 1000, wall_s: wall }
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
  const t = await target()
  try {
    await page.goto(t.d.code())
    await page.locator('[data-level="one"] [data-project] .row-main').first().click()
    await page.locator('[data-level="two"] [data-intent] .row-main').first().click()
    await expect(page.locator('[data-level="two"] .picked')).toBeVisible()
    await settledPage(page)
    let requests = 0
    page.on('request', () => requests++)
    const r = await idleShare(page)
    report({ item: 'idle CPU (decision 148): the page', browser: 'webkit', data: t.data, percent_of_one_core: r.share, requests_while_idle: requests, ...r })
    expect(r.share).toBeLessThanOrEqual(1)
  } finally {
    await t.stop()
  }
})
