// A read the service answers with a failure (page.md 11): what is shown stays, with whatever the
// user is writing in it, and the strip at the page's foot says so until it is read.
import type { Locator, Page } from '@playwright/test'
import { project, type Daemon } from './daemon'
import { choose, enter, expect, fixedTest as test, pick, settled } from './fixtures'

const FILE = { name: 'run.log', mimeType: 'text/plain', buffer: Buffer.from('x') }

const unroute = (page: Page) => page.unrouteAll({ behavior: 'ignoreErrors' })

/** Harbor, with every read of the page failing when the test says so. */
async function harborOf(page: Page, d: Daemon) {
  const harbor = await project(d, 'harbor')
  let fails = false
  await page.route(u => u.pathname.startsWith('/api/') && u.pathname !== '/api/changes', r =>
    fails && r.request().method() === 'GET' ? r.fulfill({ status: 500, json: { refused: { kind: 'broken', code: 'made.up', params: {}, message: 'made up' } } }) : r.fallback(),
  )
  const strip = page.locator('[data-connection]')
  let n = 0
  /** A goal and a to-do written elsewhere: every view of the page reads again. */
  const change = async () => {
    n += 1
    expect((await d.api.post(`/api/intents/${harbor.intent(13).id}/edit`, { goal: `A goal changed, ${n}.` })).status).toBe(200)
    expect((await d.api.post(`/api/projects/${harbor.id}/todos`, { title: `Written elsewhere, ${n}` })).status).toBe(200)
  }
  /** `field`, being typed in, and what else the user put `there` stay while every read fails, and once they are read again: by `how`. */
  const stays = async (how: 'the next change' | 'try again', field: Locator | null, there: () => Promise<void> = async () => {}) => {
    await field?.fill('half a sent')
    await there()
    await settled(page)
    fails = true
    const failed = page.waitForResponse(r => r.status() === 500)
    await change()
    await failed
    await settled(page)
    if (field) {
      await expect(field).toBeFocused()
      await page.keyboard.type('ence')
      await expect(field).toHaveValue('half a sentence')
    }
    await there()
    await expect(strip).toHaveAttribute('data-connection', 'failed')
    await expect(strip).toContainText('Could not read again; what is shown may be old: made up')
    await expect(page.locator('[data-failed]')).toHaveCount(0)
    fails = false
    // By its place: over an open dialog no role is given for what is behind it.
    const again = strip.locator('[data-place="tryAgain"]')
    if (how === 'try again') await again.click()
    else await change()
    await expect(strip).toHaveAttribute('data-connection', 'connected')
    // The press took nothing: not the dialog, not the focus, and the control goes with the words.
    await expect(again).toBeHidden()
    await settled(page)
    if (field) {
      await expect(field).toBeFocused()
      await page.keyboard.type('.')
      await expect(field).toHaveValue('half a sentence.')
    }
    await there()
  }
  return { harbor, stays }
}

/** Writes a message with a file, not sent; gives the check that both are there. */
async function message(page: Page) {
  const box = page.locator('[data-composer]')
  await box.locator('[data-box]').fill('see the log')
  await box.locator('[data-attach]').setInputFiles(FILE)
  return async () => {
    await expect(box.locator('[data-box]')).toHaveValue('see the log')
    await expect(box.locator('[data-attached]')).toContainText(FILE.name)
  }
}

test('a failed read keeps a new intent being written, over a message with a file, and the strip says so until it is read', async ({ page, d }) => {
  const { stays } = await harborOf(page, d)
  await enter(page, d, 'harbor')
  await pick(page, 'i14')
  const written = await message(page)
  await page.getByRole('button', { name: 'New intent' }).click()
  const dialog = page.getByRole('dialog')
  await dialog.getByLabel('Title').fill('Cache the index')
  await stays('try again', dialog.getByLabel('Goal'), async () => {
    await expect(dialog.getByLabel('Title')).toHaveValue('Cache the index')
    await written()
  })
  await page.keyboard.press('Escape')
  await expect(dialog).toHaveCount(0)
  await stays('the next change', null, written)
  await unroute(page)
})

test("a failed read keeps a project's settings and a delegation being written", async ({ page, d }) => {
  const { stays } = await harborOf(page, d)
  await enter(page, d, 'harbor')
  const dialog = page.getByRole('dialog')
  await page.getByRole('button', { name: 'Project menu' }).click()
  await page.getByRole('button', { name: 'Project settings' }).click()
  await stays('try again', dialog.getByRole('region', { name: 'General' }).getByLabel('Title'))
  await page.keyboard.press('Escape')
  await pick(page, 'i12')
  await page.locator('[data-not-delegated]').getByRole('button', { name: 'Delegate' }).click()
  await choose(dialog, page, 'Machine', 'desk')
  await stays('the next change', null, () => expect(dialog).toContainText('i12 starts on desk'))
  await unroute(page)
})

test('a failed read keeps a to-do and a machine being written', async ({ page, d }) => {
  const { harbor, stays } = await harborOf(page, d)
  await enter(page, d, 'harbor')
  await page.goto(`${d.origin}/p/${harbor.id}?view=todos`)
  await page.locator('[data-add-todo]').click()
  await stays('try again', page.locator('[data-todo-form="add"]').getByLabel('Title'))
  await page.goto(`${d.origin}/machines`)
  await page.locator('[data-add-machine]').click()
  await stays('the next change', page.getByRole('dialog').getByLabel('Name', { exact: true }))
  await unroute(page)
})

test("a failed read keeps an addition to a task with a file, beside its thread's message with one", async ({ page, d }) => {
  const { harbor, stays } = await harborOf(page, d)
  const intent = harbor.intent(14).id
  const task = (await d.api.get<{ items: { id: string; state: string }[] }>(`/api/intents/${intent}/tasks`)).items.find(t => t.state === 'doing' || t.state === 'todo')!
  await enter(page, d, 'harbor')
  await page.goto(`${d.origin}/p/${harbor.id}/i/${intent}?view=flow&task=${task.id}`)
  await expect(page.locator('[data-back]')).toBeVisible()
  const written = await message(page)
  const foot = page.locator('[data-task-panel] [data-foot]')
  await foot.getByRole('button', { name: 'Add to what it asks' }).click()
  await foot.locator('input[type="file"]').setInputFiles(FILE)
  await stays('try again', foot.getByRole('textbox'), async () => {
    await expect(foot.locator('[data-file]')).toBeVisible()
    await written()
  })
  await unroute(page)
})
