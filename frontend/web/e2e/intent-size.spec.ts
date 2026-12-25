import { act, choose, enter, expect, pick, row, test } from './fixtures'

test('new intent carries its size into the list and edit can clear it', async ({ page, d }) => {
  await enter(page, d, 'harbor')
  await page.getByRole('button', { name: 'New intent' }).click()
  const form = page.getByRole('dialog')
  await form.getByLabel('Title').fill('Index')
  await form.getByLabel('Goal').fill('Build the index')
  await expect(form.getByLabel('Size')).toHaveText('none')
  await choose(form, page, 'Size', 'L')
  await form.getByRole('button', { name: 'Add', exact: true }).click()
  await expect(page).toHaveURL(/\/p\/[^/]+\/i\/[^/]+$/)
  const picked = page.locator('[data-level="two"] .picked[data-intent]')
  await expect(picked.locator('[data-size]')).toHaveText('L')
  const name = (await picked.getAttribute('data-intent'))!
  await act(page, name, 'Edit…')
  await expect(form.getByLabel('Size')).toHaveText('L')
  await choose(form, page, 'Size', 'none')
  await form.getByRole('button', { name: 'Save' }).click()
  await expect(form).toBeHidden()
  await expect(picked).toContainText('Index')
  await expect(picked.locator('[data-size]')).toHaveCount(0)
  // once: the intent's id, at the address waited for above.
  const id = new URL(page.url()).pathname.split('/').pop()
  expect((await d.api.get(`/api/intents/${id}`)).intent.size).toBeNull()
})

test('edit sets the size of an existing intent', async ({ page, d }) => {
  await enter(page, d, 'harbor')
  await pick(page, 'i12')
  await act(page, 'i12', 'Edit…')
  const form = page.getByRole('dialog')
  await choose(form, page, 'Size', 'M')
  await form.getByRole('button', { name: 'Save' }).click()
  await expect(form).toBeHidden()
  await expect(row(page, 'i12').locator('[data-size]')).toHaveText('M')
})
