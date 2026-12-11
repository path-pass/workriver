// A project's to-dos (page.md 6.1), one test per user action of section 10's W18 and W18a:
// add, edit, order (drag and Alt+↑/↓), archive, restore, start; and a start by the manager,
// which moves nothing on the page. Each goes through the page to the service and checks what
// the service recorded and what the page shows after.
import type { Page } from '@playwright/test'
import { expect, test } from './fixtures'
import { project, signIn, type Daemon } from './daemon'

interface Todo {
  id: string
  title: string
  text: string
  size: string | null
  rank: number
  state: string
  intent: string | null
}

const open = async (d: Daemon, p: string) => (await d.api.get<{ items: Todo[]; archived: number }>(`/api/projects/${p}/todos`)).items
const archived = async (d: Daemon, p: string) => (await d.api.get<{ items: Todo[] }>(`/api/projects/${p}/todos?state=archived`)).items

/** Signs in and opens the project's to-dos: the project page opens on them. */
async function todos(page: Page, d: Daemon, title = 'harbor') {
  const p = await project(d, title)
  await signIn(page, d)
  await page.goto(`${d.origin}/p/${p.id}`)
  await expect(page.locator('[data-open-todos], [data-todos]').first()).toBeVisible()
  return p.id
}

const shown = (page: Page) => page.locator('[data-open-todos] > li').evaluateAll(ls => ls.map(l => l.getAttribute('data-todo')))

test('W18: add a to-do', async ({ page, d }) => {
  const p = await todos(page, d)
  await page.locator('[data-add-todo]').click()
  const form = page.locator('[data-todo-form="add"]')
  await form.getByLabel('Title').fill('Export as Markdown')
  await form.getByLabel('A few sentences').fill('Selected notes, with their files.')
  await form.getByLabel('Size').click()
  await page.getByRole('option', { name: 'M', exact: true }).click()
  await form.getByRole('button', { name: 'Add', exact: true }).click()
  await expect(form).toHaveCount(0)
  const made = (await open(d, p)).find(t => t.title === 'Export as Markdown')!
  expect(made).toMatchObject({ text: 'Selected notes, with their files.', size: 'M' })
  // At the end of the list, where `todo add` puts it.
  await expect.poll(async () => (await shown(page)).at(-1)).toBe(made.id)
})

test('W18: edit a to-do in place', async ({ page, d }) => {
  const p = await todos(page, d)
  const first = (await open(d, p))[0]!
  const row = page.locator(`[data-todo="${first.id}"]`)
  await row.getByRole('button', { name: `Actions of ${first.title}` }).click()
  await page.getByRole('button', { name: 'Edit', exact: true }).click()
  const form = row.locator('[data-todo-form="edit"]')
  await form.getByLabel('Title').fill('A new title')
  await form.getByRole('button', { name: 'Save' }).click()
  await expect(row.locator('b').first()).toHaveText('A new title')
  expect((await open(d, p))[0]!.title).toBe('A new title')
})

test('W18: order by Alt+↑ and by drag', async ({ page, d }) => {
  const p = await todos(page, d)
  const before = (await open(d, p)).map(t => t.id)
  expect(before.length).toBeGreaterThanOrEqual(3)
  await expect.poll(() => shown(page)).toEqual(before)
  // The second up one place, by its handle's key.
  await page.locator(`[data-todo="${before[1]}"] button`).first().focus()
  await page.keyboard.press('Alt+ArrowUp')
  const up = [before[1], before[0], ...before.slice(2)]
  await expect.poll(async () => (await open(d, p)).map(t => t.id)).toEqual(up)
  await expect.poll(() => shown(page)).toEqual(up)
  // The last dragged onto the first: it goes before it.
  const last = up.at(-1)!
  await page.locator(`[data-todo="${last}"]`).dragTo(page.locator(`[data-todo="${up[0]}"]`))
  const dragged = [last, ...up.slice(0, -1)]
  await expect.poll(async () => (await open(d, p)).map(t => t.id)).toEqual(dragged)
  await expect.poll(() => shown(page)).toEqual(dragged)
})

test('W18: archive asks nothing; restore puts it back at the end', async ({ page, d }) => {
  const p = await todos(page, d)
  const first = (await open(d, p))[0]!
  const row = page.locator(`[data-open-todos] [data-todo="${first.id}"]`)
  await row.getByRole('button', { name: `Actions of ${first.title}` }).click()
  await page.getByRole('button', { name: 'Archive', exact: true }).click()
  await expect(row).toHaveCount(0)
  await expect(page.getByRole('dialog')).toHaveCount(0)
  expect((await archived(d, p))[0]!.id).toBe(first.id)
  await page.locator('[data-archived] > button').click()
  const kept = page.locator(`[data-archived-todos] [data-todo="${first.id}"]`)
  await expect(kept).toBeVisible()
  await expect(kept.locator('[data-start]')).toHaveCount(0)
  await kept.locator('[data-restore]').click()
  await expect(kept).toHaveCount(0)
  await expect.poll(async () => (await open(d, p)).at(-1)?.id).toBe(first.id)
  await expect.poll(async () => (await shown(page)).at(-1)).toBe(first.id)
})

test("W18a: the user's start makes a draft and picks it", async ({ page, d }) => {
  const p = await todos(page, d)
  const first = (await open(d, p))[0]!
  await page.locator(`[data-todo="${first.id}"] [data-start]`).click()
  await expect(page).toHaveURL(/\/p\/[^/]+\/i\/[^/?]+/)
  await expect(page.locator('[data-not-delegated]')).toBeVisible()
  const intent = /\/i\/([^/?]+)/.exec(page.url())![1]
  const i = (await d.api.get<{ intent: { title: string; goal: string; state: string } }>(`/api/intents/${intent}`)).intent
  expect(i).toMatchObject({ title: first.title, goal: first.text, state: 'draft' })
  // The draft on the left, and the record card in the project channel.
  await expect(page.locator(`[data-level="two"] [data-intent]`).filter({ hasText: first.title })).toBeVisible()
  const chat = await d.api.get<{ messages: unknown[] }>(`/api/chat?${new URLSearchParams({ place: `project:${p}`, limit: '20' })}`)
  expect(chat.messages.some(m => JSON.stringify(m).includes(intent)), 'a card names the draft').toBe(true)
})

test("W18a: the manager's start does not move the page", async ({ page, d }) => {
  const p = await todos(page, d)
  const manager = async () => (await d.api.get<{ items: { role: string; intent: string | null; state: string }[] }>(`/api/agents?project=${p}&state=live`)).items.find(a => a.role === 'manager' && a.intent === null)
  await expect.poll(async () => (await manager())?.state, { timeout: 20_000 }).toBe('idle')
  const first = (await open(d, p))[0]!
  const at = page.url()
  // The scripted manager starts it with its own token, as its command line would.
  const sent = await d.api.post('/api/chat/post', { place: `project:${p}`, to: 'manager', text: `call POST /api/todos/${first.id}/start {}` })
  expect(sent.status).toBe(200)
  await expect.poll(async () => (await open(d, p)).some(t => t.id === first.id), { timeout: 30_000 }).toBe(false)
  await expect(page.locator(`[data-open-todos] [data-todo="${first.id}"]`)).toHaveCount(0)
  expect(page.url()).toBe(at)
  await expect(page.locator(`[data-level="two"] [data-intent]`).filter({ hasText: first.title })).toBeVisible()
})
