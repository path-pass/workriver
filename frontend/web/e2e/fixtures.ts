// The page signed in on a daemon of its own, per test.
import { test as base, expect, type Locator, type Page, type Route } from '@playwright/test'
import { daemon, signIn, type Daemon, type Forward, type Options, type Profile } from './daemon'

export const test = base.extend<{ d: Daemon; seeded: { profile: Profile; options: Options } }>({
  seeded: [{ profile: 'small', options: {} }, { option: true }],
  d: async ({ seeded }, use) => {
    const d = await daemon(seeded.profile, seeded.options)
    await use(d)
    await d.stop()
  },
})
export { expect }

/** Signs in and enters the project `title` (level two). */
export async function enter(page: Page, d: Daemon, title: string, through?: Forward) {
  await signIn(page, d, through)
  await page.locator(`[data-level="one"] [data-project="${title}"] .row-main`).click()
  await expect(page.locator('[data-level="two"] h2')).toHaveText(title)
}

/** The row of intent `name` (`i3`) on level two. */
export const row = (page: Page, name: string): Locator => page.locator(`[data-level="two"] [data-intent="${name}"]`)

/** Picks an intent on level two. */
export async function pick(page: Page, name: string) {
  await row(page, name).locator('.row-main').click()
  await expect(row(page, name)).toHaveClass(/picked/)
}

/** Chooses `option` in the select labelled `label` inside `scope`. */
export async function choose(scope: Locator, page: Page, label: string | RegExp, option: string | RegExp) {
  await scope.getByLabel(label).click()
  await page.getByRole('option', { name: option }).click()
}

/** Opens a picked intent's menu and one of its actions. */
export async function act(page: Page, name: string, action: string | RegExp) {
  await row(page, name).getByRole('button', { name: new RegExp(`Actions of ${name}`) }).click()
  await page.getByRole('button', { name: action }).click()
}

/** Waits until the page has read nothing for a while (the daemon's start settles: agents
 *  brought back make notices for a second or two). */
export async function settled(page: Page) {
  let last = Date.now()
  const on = () => (last = Date.now())
  page.on('request', on)
  await expect.poll(() => Date.now() - last, { timeout: 30_000 }).toBeGreaterThan(1500)
  page.off('request', on)
}

/**
 * Answers a GET with the service's own answer, changed by `change`. Playwright's fetch can
 * meet a keep-alive connection the service has just closed (ECONNRESET): tried again then.
 */
export async function rewrite(r: Route, change: (body: any) => void) {
  for (let tries = 1; ; tries++) {
    try {
      const res = await r.fetch()
      const body = await res.json()
      change(body)
      return await r.fulfill({ response: res, json: body })
    } catch (e) {
      if (tries >= 3 || !/ECONNRESET|socket hang up/.test(String(e))) throw e
    }
  }
}
