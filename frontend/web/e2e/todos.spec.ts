// A project's to-dos (page.md 6.1), one test per user action of section 10's W18 and W18a:
// add, edit, order (drag and Alt+↑/↓), archive, restore, start; and a start by the manager,
// which moves nothing on the page. Each goes through the page to the service and checks what
// the service recorded and what the page shows after.
import type { Locator, Page } from '@playwright/test'
import { expect, managersRestarted, test } from './fixtures'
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
  // The same by its handle, a button, which is where the user takes it: the last again.
  const handled = [dragged.at(-1)!, ...dragged.slice(0, -1)]
  const handle = page.locator(`[data-todo="${handled[0]}"]`).getByRole('button', { name: /^Move / })
  await handle.dragTo(page.locator(`[data-todo="${dragged[0]}"]`))
  await expect.poll(async () => (await open(d, p)).map(t => t.id)).toEqual(handled)
  await expect.poll(() => shown(page)).toEqual(handled)
})

// Dispatched for an input method's key, which Playwright cannot drive; pressed for the user's own.
const dispatched = (its: { isComposing?: true; keyCode?: 229 }) => async (form: Locator) => {
  const free = await form.getByLabel('Title').evaluate((e, its) => e.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', altKey: true, bubbles: true, cancelable: true, ...its })), its)
  // once: what this one key was told.
  expect(free, "the key's own act in the field stays").toBe(true)
}
for (const [how, press] of [
  ['a key of an input method while it composes', dispatched({ isComposing: true })],
  ['the key that ends its composition in WebKit', dispatched({ keyCode: 229 })],
  ['Alt+↓ in a text', async form => {
    await dispatched({})(form)
    await form.getByLabel('Title').press('Alt+ArrowDown')
  }],
  ['Alt+↓ on the size, then in its list', async (form, page) => {
    await form.getByLabel('Size').press('Alt+ArrowDown')
    await expect(page.getByRole('option').first()).toBeVisible()
    await page.keyboard.press('Alt+ArrowDown')
    await page.keyboard.press('Escape')
    await expect(page.getByRole('option')).toHaveCount(0)
  }],
] as [string, (form: Locator, page: Page) => Promise<void>][])
  test(`W18: ${how} in the edit form orders nothing`, async ({ page, d }) => {
    const p = await todos(page, d)
    const before = (await open(d, p)).map(t => t.id)
    const ranked: string[] = []
    page.on('request', r => {
      const m = /\/api\/todos\/([^/]+)\/rank$/.exec(r.url())
      if (m) ranked.push(m[1]!)
    })
    const row = page.locator(`[data-todo="${before[0]}"]`)
    await row.getByRole('button', { name: /^Actions of/ }).click()
    await page.getByRole('button', { name: 'Edit', exact: true }).click()
    const form = row.locator('[data-todo-form="edit"]')
    await press(form, page)
    await expect(form).toBeVisible()
    // The handle of the row under it orders still, and is the only one that did.
    await page.locator(`[data-todo="${before[2]}"] button`).first().press('Alt+ArrowUp')
    const after = [before[0], before[2], before[1], ...before.slice(3)]
    await expect.poll(async () => (await open(d, p)).map(t => t.id)).toEqual(after)
    await expect.poll(() => shown(page)).toEqual(after)
    expect(ranked).toEqual([before[2]])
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
  // once: the intent's id, at the address waited for above.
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
  await managersRestarted(d, p)
  const first = (await open(d, p))[0]!
  const at = page.url()
  // The scripted manager starts it with its own token, as its command line would.
  const sent = await d.api.post('/api/chat/post', { place: `project:${p}`, to: 'manager', text: `call POST /api/todos/${first.id}/start {}` })
  expect(sent.status).toBe(200)
  await expect.poll(async () => (await open(d, p)).some(t => t.id === first.id)).toBe(false)
  await expect(page.locator(`[data-open-todos] [data-todo="${first.id}"]`)).toHaveCount(0)
  // once: with the to-do gone, the address has not changed.
  expect(page.url()).toBe(at)
  await expect(page.locator(`[data-level="two"] [data-intent]`).filter({ hasText: first.title })).toBeVisible()
})

interface PutOff { intent: string; takes: boolean; finding: { id: string; task: string; state: string } }
const putOff = async (d: Daemon, p: string): Promise<PutOff[]> => {
  const { items, intents } = await d.api.get<{ items: Omit<PutOff, 'takes'>[]; intents: { id: string; takes: boolean }[] }>(`/api/projects/${p}/put-off`)
  return items.map(i => ({ ...i, takes: intents.find(x => x.id === i.intent)!.takes }))
}

/** Two of the sample's findings put off in one intent under way, in the to-dos' last group. */
async function twoPutOff(page: Page, d: Daemon) {
  const p = await todos(page, d)
  const off = (await putOff(d, p)).filter(i => i.takes && i.finding.state === 'deferred')
  const two = off.filter(i => i.intent === off[0]!.intent).slice(0, 2)
  expect(two, 'the sample has two put off in one intent').toHaveLength(2)
  const row = (k: number) => page.locator(`[data-put-off] [data-finding="${two[k]!.finding.id}"]`)
  const state = async (k: number) => (await putOff(d, p)).find(i => i.finding.id === two[k]!.finding.id)?.finding.state
  return { p, two, row, state, acts: page.locator('[data-put-off-acts]') }
}

for (const width of [420, 1440])
  test(`at ${width} px W37: findings put off are done together, one of them is dropped then, with a reason`, async ({ page, d }) => {
    const { row, state, acts } = await twoPutOff(page, d)
    await page.setViewportSize({ width, height: 800 })
    if (width < 960) await page.locator('[data-width="narrow"] > nav button').nth(1).click()
    await row(0).getByRole('checkbox').check()
    // The acts are in sight from the first pick, wherever the list stands.
    await expect(acts.getByRole('button', { name: 'Do together' })).toBeInViewport()
    await row(1).getByRole('checkbox').check()
    await expect(acts).toContainText('2 selected')
    await acts.getByRole('button', { name: 'Do together' }).click()
    await expect(row(0)).toContainText('scheduled')
    await expect(row(1)).toContainText('scheduled')
    await expect.poll(() => state(0)).toBe('scheduled')
    await row(1).getByRole('checkbox').check()
    await expect(acts.getByRole('button', { name: 'Do together' })).toBeDisabled()
    await acts.getByRole('button', { name: 'Drop', exact: true }).click()
    await acts.getByRole('textbox').fill('the screen is gone')
    await acts.getByRole('button', { name: 'Drop 1' }).click()
    await expect(row(1)).toHaveCount(0)
    await expect(row(0)).toBeVisible()
    await expect.poll(() => state(1)).toBeUndefined()
  })

test("a finding put off leads to its review, unfolded there; its text ticks nothing", async ({ page, d }) => {
  const { two, row } = await twoPutOff(page, d)
  await row(0).getByRole('button').first().click()
  const f = two[0]!.finding
  await expect(page.locator(`[data-task-panel="${f.task}"] [data-finding="${f.id}"]`).getByText('If left alone')).toBeVisible()
  await page.goBack()
  await expect(row(0).getByRole('checkbox')).not.toBeChecked()
})
