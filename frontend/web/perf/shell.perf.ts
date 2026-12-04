// Items 1 and 13 for the shell (page.md 21.7: reported for P1, not P1's to hold).
import { expect, test } from '@playwright/test'
import { report, samples, stats, target } from './measure'

let t: Awaited<ReturnType<typeof target>>
test.beforeAll(async () => {
  t = await target()
})
test.afterAll(async () => t.stop())

test('item 13: first open to usable (signed in, a new context each time)', async ({ browser, browserName }) => {
  // Signed in once; each sample opens the page cold in a new context with that session.
  const first = await browser.newContext()
  const p = await first.newPage()
  const u = new URL(t.d.code())
  await p.goto(`${u.origin}/${u.hash}`)
  await expect(p.locator('[data-level="one"] [data-project]').first()).toBeVisible()
  const token = await p.evaluate(() => localStorage.getItem('workriver.session'))
  await first.close()
  const xs = await samples(50, async () => {
    const c = await browser.newContext()
    await c.addInitScript(tk => localStorage.setItem('workriver.session', tk!), token)
    const page = await c.newPage()
    await page.goto(`${u.origin}/?perf=1`)
    await page.waitForFunction(() => performance.getEntriesByName('left:one').length > 0 && document.querySelector('[data-level="one"] [data-project]'))
    const ms = await page.evaluate(() => performance.getEntriesByName('left:one')[0]!.startTime)
    await c.close()
    return ms
  })
  report({ item: '13 first open to usable (navigation start → level one drawn)', browser: browserName, data: t.data, ms: stats(xs) })
})

test('item 1: a click on an intent → the frame that shows it picked', async ({ page, browserName }) => {
  const u = new URL(t.d.code())
  await page.goto(`${u.origin}/${u.hash}`)
  await page.locator('[data-level="one"] [data-project] .row-main').first().click()
  await expect(page.locator('[data-level="two"] [data-intent]').nth(1)).toBeVisible()
  const xs = await samples(50, async k =>
    page.evaluate(async k => {
      const rows = [...document.querySelectorAll<HTMLElement>('[data-level="two"] [data-intent]')]
      const row = rows[k % 2]!
      const t0 = performance.now()
      row.querySelector<HTMLElement>('.row-main')!.click()
      await new Promise<void>(ok => {
        const check = () => (row.classList.contains('picked') ? ok() : requestAnimationFrame(check))
        check()
      })
      const frame = await new Promise<number>(ok => requestAnimationFrame(ok))
      return frame - t0
    }, k),
  )
  report({ item: '1 a click → the frame that shows it (picking an intent)', browser: browserName, data: t.data, ms: stats(xs) })
})
