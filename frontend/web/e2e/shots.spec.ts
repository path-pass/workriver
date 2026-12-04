// Screenshots of the left column's two levels, wide and narrow (attached to the delivery).
import { mkdirSync } from 'node:fs'
import { resolve } from 'node:path'
import { expect, test } from '@playwright/test'
import { daemon, signIn, type Daemon } from './daemon'
import { settled } from './fixtures'

const OUT = resolve(import.meta.dirname, '../../../.local/shots')
let d: Daemon
test.beforeAll(async () => {
  mkdirSync(OUT, { recursive: true })
  d = await daemon('small')
})
test.afterAll(async () => d.stop())

for (const [width, size] of [['wide', { width: 1440, height: 900 }], ['narrow', { width: 420, height: 860 }]] as const) {
  test(`the left column's two levels, ${width}`, async ({ page, browserName }) => {
    const errors: string[] = []
    page.on('console', m => m.type() === 'error' && errors.push(m.text()))
    page.on('pageerror', e => errors.push(String(e)))
    await page.setViewportSize(size)
    await signIn(page, d)
    if (width === 'narrow') await page.getByRole('button', { name: /projects|项目|プロジェクト/i }).first().click()
    await expect(page.locator('[data-level="one"] [data-project]').first()).toBeVisible()
    await page.locator('[data-manager-line]').first().waitFor()
    await settled(page)
    await page.screenshot({ path: `${OUT}/level-one-${width}-${browserName}.png` })
    await page.locator('[data-level="one"] [data-project] .row-main').first().click()
    await expect(page.locator('[data-level="two"] [data-intent]').first()).toBeVisible()
    await page.locator('[data-level="two"] [data-intent] .row-main').first().click()
    if (width === 'narrow') await page.getByRole('button', { name: /^(projects|项目|プロジェクト)/i }).first().click()
    await expect(page.locator('[data-level="two"] .picked')).toBeVisible()
    await settled(page)
    await page.mouse.move(0, 0)
    await page.screenshot({ path: `${OUT}/level-two-${width}-${browserName}.png` })
    expect(errors).toEqual([])
  })
}
