// A project's schedules (page.md 6.1, W42): made, run, paused, changed and deleted on the
// page, in real browsers. The manager is the made-up harness's: it does what the last word of a
// run says, and "reply" is a turn with an output.
import { project, signIn, type Daemon } from './daemon'
import { choose, enter, expect, idleManager, rewrite, test } from './fixtures'
import { moved, places } from './still'
import type { Page } from '@playwright/test'
import type { ProjectSchedules, ScheduleRule } from '../src/next/api/wire'

// Another zone than any the tests name.
test.use({ timezoneId: 'Asia/Tokyo' })

const view = (page: Page) => page.locator('[data-schedules]')
const row = (page: Page, words: string) => page.locator('[data-schedule]').filter({ hasText: words })
const read = (d: Daemon, id: string) => d.api.get<ProjectSchedules>(`/api/projects/${id}/schedules`)
async function make(d: Daemon, id: string, text: string, rule: ScheduleRule = { kind: 'every', minutes: 1440 }) {
  expect((await d.api.post(`/api/projects/${id}/schedules`, { text, rule })).status).toBe(200)
}
async function change(page: Page, words: string, item = 'Change') {
  await row(page, words).getByRole('button', { name: /^Actions of / }).click()
  await page.getByRole('button', { name: item, exact: true }).click()
}

test('by key 4: made in the form, run once for two presses, paused, changed and deleted, no row moving by itself', async ({ page, d }) => {
  const { id } = await project(d, 'harbor')
  await idleManager(d, id)
  await page.setViewportSize({ width: 1440, height: 900 })
  await enter(page, d, 'harbor')
  await page.getByRole('link', { name: 'Project page' }).or(page.getByRole('button', { name: /^Project page/ })).click()
  await page.keyboard.press('4')
  await expect(page.getByRole('tab', { name: 'Schedules' })).toHaveAttribute('aria-selected', 'true')
  await expect(view(page)).toContainText('None yet')
  await page.reload()
  await expect(view(page)).toContainText('None yet')

  // A text of the rules that is not empty is no link.
  await expect(view(page).getByRole('button', { name: /empty\.$/ })).toHaveText(['Rules for running the work: empty.', 'Rules for the manager: empty.'])
  expect((await d.api.post(`/api/projects/${id}/rules`, { audience: 'leads', on: 0, text: 'Small steps.' })).status).toBe(200)
  await expect(view(page).getByRole('button', { name: /empty\.$/ })).toHaveText(['Rules for the manager: empty.'])
  await view(page).getByRole('button', { name: /empty\.$/ }).click()
  await expect(page.getByRole('tab', { name: 'The manager' })).toHaveAttribute('aria-selected', 'true')
  await page.keyboard.press('Escape')

  await page.getByRole('button', { name: 'Scheduled instruction' }).click()
  const form = page.locator('[data-schedule-form]')
  await expect(form.getByLabel('Time zone')).toHaveText('Asia/Tokyo')
  await expect(form).toContainText(/First run if you save now: .*8:00/)
  await form.getByLabel('Instruction to the manager').fill('Note the nightly builds.\nThen reply')
  await form.getByRole('radio', { name: 'Every N hours' }).click()
  await choose(form, page, /^Hours$/, /^3.5$/)
  await expect(form).toContainText('Every 3.5 hours, from when you save')
  await expect(form).toContainText('Up to 7 regular runs in 24 hours')
  await expect(form).not.toContainText('First run')
  await form.getByRole('button', { name: 'Save' }).click()
  await expect(form).toBeHidden()

  const nightly = row(page, 'Note the nightly builds.')
  await expect(nightly).toContainText('Every 3.5 hours')
  await expect(nightly).toContainText('Not run yet')
  const before = await places(view(page))
  await nightly.getByRole('button', { name: 'Run now' }).dblclick()
  await expect(nightly).toContainText('took effect')
  await expect(nightly.getByRole('button', { name: 'Run now' })).toBeDisabled()
  expect(await moved(view(page), before)).toEqual([])
  await expect(nightly.getByRole('button', { name: 'Run now' })).toBeEnabled()
  const [one] = (await read(d, id)).items
  expect((await d.api.get<{ messages: { record: { kind: string } | null }[] }>(`/api/chat?place=project:${id}&limit=100`)).messages.filter(m => m.record?.kind === 'schedule')).toHaveLength(1)
  await nightly.getByRole('button', { name: /^Last: / }).click()
  await expect(page).toHaveURL(new RegExp(`view=schedules.*#m-${one!.last!.message}$`))
  await expect(page.locator(`[data-message="${one!.last!.message}"]`)).toBeInViewport()

  await nightly.getByRole('button', { name: 'Pause' }).click()
  await expect(nightly).toContainText('Paused')
  await expect(nightly.getByRole('button', { name: 'Run now' })).toBeDisabled()
  await nightly.getByRole('button', { name: 'Resume' }).click()
  await expect(nightly).toContainText('Next: ')

  await change(page, 'nightly')
  await expect(form).toContainText('Work from earlier runs goes on.')
  await form.getByLabel('Instruction to the manager').fill('Note the weekly builds.')
  await form.getByRole('button', { name: 'Save' }).click()
  await change(page, 'weekly', 'Delete')
  await expect(page.getByRole('dialog')).toContainText('Work from earlier runs goes on.')
  await page.getByRole('dialog').getByRole('button', { name: 'Delete' }).click()
  await expect(view(page)).toContainText('None yet')
})

test('the first run is in the browser’s time, whatever the rule’s zone; the same rule keeps its next', async ({ page, d }) => {
  const { id } = await project(d, 'harbor')
  // Four hours west of Greenwich: 08:00 there is 12:00 UTC, 21:00 in this browser.
  await make(d, id, 'over the sea', { kind: 'daily', at: '08:00', zone: 'Etc/GMT+4' })
  await page.setViewportSize({ width: 420, height: 860 })
  await signIn(page, d, { path: `/p/${id}?view=schedules` })
  await page.getByRole('navigation', { name: 'Places' }).getByRole('button', { name: 'Work' }).click()
  await expect(row(page, 'over the sea')).toContainText(/Daily at 08:00 \(Etc\/GMT\+4\).*Next: .* 9:00/)
  await change(page, 'over the sea')
  const comes = page.locator('[data-comes-to]')
  await expect(comes).toHaveText(/^Next: .* 9:00/)
  await page.getByLabel('Time', { exact: true }).fill('07:30')
  await expect(comes).toHaveText(/^First run if you save now: .* 8:30/)
  await page.getByLabel('Time', { exact: true }).fill('08:00')
  await expect(comes).toHaveText(/^Next: .* 9:00/)
})

test('an old page’s run is refused in its row, and what another page made or deleted moves nothing', async ({ page, d }) => {
  const { id } = await project(d, 'harbor')
  await idleManager(d, id)
  await make(d, id, 'the first\nreply')
  await make(d, id, 'the second')
  const [first] = (await read(d, id)).items
  expect((await d.api.post(`/api/schedules/${first!.id}/run`, { last: null })).status).toBe(200)
  await expect.poll(async () => (await read(d, id)).items[0]!.last?.said.word).toBe('took_effect')
  await page.route(u => u.pathname === `/api/projects/${id}/schedules`, r => rewrite(r, (b: ProjectSchedules) => { for (const s of b.items) if (s.id === first!.id) s.last = null }))
  await signIn(page, d, { path: `/p/${id}?view=schedules` })
  await row(page, 'the first').getByRole('button', { name: 'Run now' }).click()
  await expect(row(page, 'the first')).toContainText('There is a newer run than the page showed.')

  const before = await places(view(page))
  await make(d, id, 'the third')
  expect((await d.api.post(`/api/schedules/${first!.id}/delete`, {})).status).toBe(200)
  await expect(row(page, 'the first')).toContainText('Deleted')
  await expect(page.getByRole('button', { name: '1 new' })).toBeVisible()
  expect(await moved(view(page), before)).toEqual([])
  await page.getByRole('button', { name: '1 new' }).click()
  await expect(page.locator('[data-schedule]')).toHaveCount(2)
})
