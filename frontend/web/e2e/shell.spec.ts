// The page's frame (page.md 3, 4, 13).
import { signIn } from './daemon'
import { enter, expect, pick, test } from './fixtures'

test('back_to_level_one_keeps_the_middle', async ({ page, d }) => {
  await enter(page, d, 'harbor')
  await pick(page, 'i13')
  const url = page.url()
  const middle = page.getByRole('main')
  await expect(middle).toContainText('Speed up the cache')
  await page.getByRole('button', { name: 'All projects' }).click()
  await expect(page.locator('[data-level="one"]')).toBeVisible()
  await expect(middle).toContainText('Speed up the cache')
  expect(page.url()).toBe(url)
  // Esc on the left column does the same.
  await page.locator('[data-level="one"] [data-project="lantern"] .row-main').click()
  await expect(page.locator('[data-level="two"] h2')).toHaveText('lantern')
  await page.locator('[data-level="two"] h2').click()
  await page.getByRole('button', { name: 'Project page' }).focus()
  await page.keyboard.press('Escape')
  await expect(page.locator('[data-level="one"]')).toBeVisible()
  await expect(middle).toContainText('lantern')
})

test('narrow_is_one_column_with_its_bar', async ({ page, d }) => {
  await page.setViewportSize({ width: 600, height: 900 })
  await signIn(page, d)
  const bar = page.getByRole('navigation', { name: 'Places' })
  await expect(bar.getByRole('button')).toHaveText(['Projects', 'Work', 'Conversation'])
  // The conversation first, alone.
  await expect(bar.getByRole('button', { name: 'Conversation' })).toHaveAttribute('aria-current', 'page')
  await expect(page.locator('[data-level]')).toHaveCount(0)
  await expect(page.getByRole('main')).toHaveCount(0)
  await bar.getByRole('button', { name: 'Projects' }).click()
  await page.locator('[data-level="one"] [data-project="harbor"] .row-main').click()
  await page.locator('[data-level="two"] [data-intent="i13"] .row-main').click()
  // Picking an intent shows its work, alone.
  await expect(bar.getByRole('button', { name: 'Work' })).toHaveAttribute('aria-current', 'page')
  await expect(page.locator('[data-level]')).toHaveCount(0)
  await expect(page.getByText('Speed up the cache').first()).toBeVisible()
})

test('medium width folds the left column to a strip that opens over the middle', async ({ page, d }) => {
  await page.setViewportSize({ width: 1100, height: 900 })
  await signIn(page, d)
  await expect(page.locator('[data-level]')).toHaveCount(0)
  await page.getByRole('button', { name: 'Open the projects' }).click()
  await expect(page.locator('[data-level="one"]')).toBeVisible()
})

test('go to finds an intent by name', async ({ page, d }) => {
  await signIn(page, d)
  await expect(page.locator('[data-project="harbor"]')).toBeVisible()
  await page.keyboard.press('ControlOrMeta+k')
  await page.getByRole('dialog').getByRole('textbox').fill('the cache')
  await expect(page.getByRole('option')).toHaveText(['i13Speed up the cache'])
  await page.keyboard.press('Enter')
  await expect(page.locator('[data-level="two"] .picked')).toContainText('Speed up the cache')
})
