// A project's rules (page.md 4): written, suggested by the manager, read and answered, in
// real browsers. The manager is the made-up harness's: it suggests by the service's own route.
import { project, signIn, type Daemon } from './daemon'
import { enter, expect, idleManager, settled, test } from './fixtures'
import type { Locator, Page } from '@playwright/test'
import type { Audience, ProjectRules } from '../src/next/api/wire'

/** The manager of `id` suggests `text`, after version `after` of that text. */
async function suggest(d: Daemon, id: string, audience: Audience, after: number, text: string) {
  const ask = `call POST /api/projects/${id}/rules/propose ${JSON.stringify({ audience, after, text, why: `because of ${after + 1}` })}`
  expect((await d.api.post('/api/chat/post', { place: `project:${id}`, to: 'manager', text: ask })).status).toBe(200)
  await expect.poll(async () => (await d.api.get<ProjectRules>(`/api/projects/${id}/rules`)).items.find(r => r.audience === audience)!.suggestion?.no).toBe(after + 1)
}

const dialog = (page: Page) => page.getByRole('dialog', { name: 'Rules of harbor' })
const tab = (page: Page, name: string) => dialog(page).getByRole('tab', { name })
const field = (page: Page, name: string) => dialog(page).getByRole('textbox', { name })
const button = (page: Page, name: string) => dialog(page).getByRole('button', { name, exact: true })
const lines = (page: Page) => dialog(page).locator('[data-line]:visible')

async function open(page: Page) {
  await page.getByRole('button', { name: 'Project menu' }).click()
  await page.getByRole('button', { name: 'Project rules' }).click()
  await expect(dialog(page)).toBeVisible()
}
const close = async (page: Page) => {
  await button(page, 'Close').click()
  await expect(dialog(page)).toBeHidden()
}

test('written, suggested, read whole and accepted; a draft in another tab and an emptied text are kept; an older window is refused', async ({ page, d, browser }) => {
  const { id } = await project(d, 'harbor')
  await idleManager(d, id)
  await page.setViewportSize({ width: 1440, height: 900 })
  await enter(page, d, 'harbor')

  await open(page)
  await expect(tab(page, 'Everyone')).toHaveAttribute('aria-selected', 'true')
  await field(page, 'Rules for everyone').fill('English only.\nNo path of this machine.  ')
  await button(page, 'Save').click()
  await expect(dialog(page)).toContainText('Version 1, in force since')
  // As it is stored: what shows nothing at the end is gone.
  await expect(field(page, 'Rules for everyone')).toHaveValue('English only.\nNo path of this machine.')
  await close(page)

  // A suggestion for another text, longer than the window, its last line with a joiner that makes no emoji.
  const text = [...Array.from({ length: 60 }, (_, k) => `Rule ${k + 1}`), 'Run ©\u200d® only.'].join('\n')
  await suggest(d, id, 'leads', 0, text)
  const card = page.locator('[data-card="rules"]')
  await expect(card).toContainText('Suggests a change to the project’s rules for running the work')
  await expect(card).toContainText('waits for you')
  await expect(card).toContainText('because of 1')
  await card.getByRole('button', { name: 'open the rules' }).click()
  await expect(tab(page, 'Running the work')).toHaveAttribute('aria-selected', 'true')
  await expect(lines(page)).toHaveCount(61)
  await expect(lines(page).last()).toHaveText('+Run ©⟨U+200D⟩® only.')
  // Its answers are under its end: to press one, the user has gone past the whole of it.
  await expect(button(page, 'Accept')).not.toBeInViewport()

  // once: the long tab is drawn whole; a short one leaves the tabs where they are.
  const tabs = await tab(page, 'Everyone').boundingBox()
  await tab(page, 'The manager').click()
  await expect.poll(() => tab(page, 'Everyone').boundingBox()).toEqual(tabs)
  await field(page, 'Rules for the manager').fill('Report in the evening.')
  await tab(page, 'Running the work').click()
  await button(page, 'Accept').click()
  await expect(lines(page)).toHaveCount(0)
  await expect(field(page, 'Rules for running the work')).toHaveValue(text)
  await expect(tab(page, 'The manager')).toContainText('not saved')
  await tab(page, 'The manager').click()
  await expect(field(page, 'Rules for the manager')).toHaveValue('Report in the evening.')

  await tab(page, 'Everyone').click()
  await field(page, 'Rules for everyone').fill('')
  await close(page)
  await expect(card).not.toContainText('waits for you')

  // A second window saves the same text meanwhile.
  const other = await browser.newContext()
  try {
    const second = await other.newPage()
    await signIn(second, d, { path: `/p/${id}` })
    await open(second)
    await field(second, 'Rules for everyone').fill('English only.\nTheirs.')
    await button(second, 'Save').click()
    await expect(dialog(second)).toContainText('Version 2, in force since')
  } finally {
    await other.close()
  }
  await open(page)
  await expect(field(page, 'Rules for everyone')).toHaveValue('')
  await field(page, 'Rules for everyone').fill('English only.\nMine.')
  await button(page, 'Save').click()
  await expect(dialog(page)).toContainText('version 2 is in force. Yours are not saved')
  await expect(field(page, 'Rules for everyone')).toHaveValue('English only.\nMine.')
  await button(page, 'Show the present text').click()
  await expect(lines(page)).toHaveText([' English only.', '-Theirs.', '+Mine.'])
  await button(page, 'Save').click()
  await expect(dialog(page)).toContainText('Version 3, in force since')
  await expect(field(page, 'Rules for everyone')).toHaveValue('English only.\nMine.')
})

test('a present text that comes after the window was closed is not taken for seen: the next save is refused too', async ({ page, d }) => {
  const { id } = await project(d, 'harbor')
  await enter(page, d, 'harbor')
  await open(page)
  await field(page, 'Rules for everyone').fill('Mine.')
  // Another window saves the same text meanwhile.
  expect((await d.api.post(`/api/projects/${id}/rules`, { audience: 'everyone', on: 0, text: 'Theirs.' })).status).toBe(200)
  const refused = dialog(page).getByText('version 1 is in force. Yours are not saved')
  await button(page, 'Save').click()
  await expect(refused).toBeVisible()

  let release = () => {}
  const held = new Promise<void>(r => { release = r })
  const rules = `**/api/projects/${id}/rules`
  await page.route(rules, async route => {
    await held
    await route.continue()
  })
  const asked = page.waitForRequest(rules)
  await button(page, 'Show the present text').click()
  const present = (await asked).response()
  await close(page)
  release()
  await (await present)!.finished()

  await open(page)
  await expect(field(page, 'Rules for everyone')).toHaveValue('Mine.')
  await button(page, 'Save').click()
  await expect(refused).toBeVisible()
  expect((await d.api.get<ProjectRules>(`/api/projects/${id}/rules`)).items[0]!.text).toBe('Theirs.')
  // Shown, its place is taken.
  await button(page, 'Show the present text').click()
  await expect(lines(page)).toHaveText(['-Theirs.', '+Mine.'])
  await button(page, 'Save').click()
  await expect(dialog(page)).toContainText('Version 2, in force since')
})

test('a save that ends after the window was opened again, with a later version in force, leaves that one shown', async ({ page, d }) => {
  const { id } = await project(d, 'harbor')
  await enter(page, d, 'harbor')
  await open(page)
  await field(page, 'Rules for everyone').fill('Mine.')

  // It is made, and its answer is held.
  let [release, made] = [() => {}, () => {}]
  const held = new Promise<void>(r => { release = r })
  const written = new Promise<void>(r => { made = r })
  await page.route(`**/api/projects/${id}/rules`, async route => {
    if (route.request().method() !== 'POST') return route.continue()
    const response = await route.fetch()
    made()
    await held
    await route.fulfill({ response })
  })
  await button(page, 'Save').click()
  await written
  await close(page)
  expect((await d.api.post(`/api/projects/${id}/rules`, { audience: 'everyone', on: 1, text: 'Theirs.' })).status).toBe(200)
  await open(page)
  await expect(dialog(page)).toContainText('Version 2, in force since')
  await expect(field(page, 'Rules for everyone')).toHaveValue('Mine.')
  // What the page reads from now on stays on its way, so that nothing but the answer draws the window again.
  await settled(page)
  await page.route('**/api/**', route => (route.request().method() === 'GET' ? undefined : route.fallback()))
  release()

  await expect(field(page, 'Rules for everyone')).toHaveValue('Theirs.')
  await field(page, 'Rules for everyone').fill('Theirs, and mine.')
  await button(page, 'Save').click()
  await expect(dialog(page)).toContainText('Version 3, in force since')
})

test('a mark that comes moves no tab', async ({ page, d }) => {
  const { id } = await project(d, 'harbor')
  await idleManager(d, id)
  await enter(page, d, 'harbor')
  await open(page)
  const places = () => dialog(page).getByRole('tab').evaluateAll(tabs => tabs.map(x => { const { x: left, y } = x.getBoundingClientRect(); return [left, y] }))
  // The window is there before its text is read, and has no tabs until then.
  await expect(dialog(page).getByRole('tab')).toHaveCount(3)
  // once: the window is drawn and nothing new has come yet.
  const before = await places()
  const suggested = tab(page, 'Everyone').getByText('suggestion')
  await expect(suggested).toBeHidden()
  await suggest(d, id, 'everyone', 0, 'The first.')
  await expect(suggested).toBeVisible()
  await field(page, 'Rules for everyone').fill('Mine.')
  await expect(tab(page, 'Everyone').getByText('not saved')).toBeVisible()
  // once: both marks are drawn, and they came in the order that moved the tabs.
  expect(await places()).toEqual(before)
})

test('closed, the keyboard is back where the window was opened from, but after a link that leads elsewhere', async ({ page, d }) => {
  const { id } = await project(d, 'harbor')
  await idleManager(d, id)
  await enter(page, d, 'harbor')
  const menu = page.getByRole('button', { name: 'Project menu' })
  const byKeys = async (at: Locator) => {
    await at.focus()
    await page.keyboard.press('Enter')
  }
  for (const [item, title] of [['Project rules', 'Rules of harbor'], ['Project settings', 'Settings of harbor']] as const) {
    await byKeys(menu)
    await byKeys(page.getByRole('button', { name: item, exact: true }).last())
    await expect(page.getByRole('dialog', { name: title })).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(menu).toBeFocused()
  }
  await open(page)
  await close(page)
  await expect(menu).toBeFocused()

  await suggest(d, id, 'everyone', 0, 'The first.')
  const card = page.locator('[data-card="rules"]').getByRole('button', { name: 'open the rules' })
  await byKeys(card)
  await expect(dialog(page)).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(card).toBeFocused()
  await card.click()
  // As it takes the keyboard, the window sets the timer from which on it hears a press beside it.
  await expect(dialog(page).locator(':focus')).toBeVisible()
  await page.evaluate(() => new Promise(done => setTimeout(done)))
  await page.mouse.click(4, 4)
  await expect(dialog(page)).toBeHidden()
  await expect(card).toBeFocused()

  await byKeys(card)
  await button(page, 'See its message').click()
  await expect(dialog(page)).toBeHidden()
  await expect(card).not.toBeFocused()
})

const aimed = async (page: Page, at: Locator) => {
  await at.scrollIntoViewIfNeeded()
  const b = (await at.boundingBox())!
  await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2)
}

for (const by of ['pointer', 'keyboard'] as const)
  test(`a suggestion replaced while it is read is not answered in its place, by ${by}`, async ({ page, d }) => {
    const { id } = await project(d, 'harbor')
    await idleManager(d, id)
    await suggest(d, id, 'everyone', 0, 'The first.')
    const answers: string[] = []
    page.on('request', r => { if (/\/api\/rules\/[^/]+\/(accept|decline)$/.test(r.url())) answers.push(r.url()) })
    await enter(page, d, 'harbor')
    await open(page)
    await expect(lines(page)).toHaveText(['+The first.'])
    // once: the window is drawn and nothing new has come yet.
    const before = await button(page, 'Save').boundingBox()
    // The press is made on the one, and ends on what is there then.
    if (by === 'pointer') {
      await aimed(page, button(page, 'Accept'))
      await page.mouse.down()
    } else await button(page, 'Accept').focus()
    await suggest(d, id, 'everyone', 1, 'The second.')
    await expect(dialog(page)).toContainText('This suggestion no longer stands.')
    await expect.poll(() => button(page, 'Save').boundingBox()).toEqual(before)
    if (by === 'pointer') await page.mouse.up()
    else await page.keyboard.press('Enter')
    await expect(lines(page)).toHaveText(['+The first.'])

    // Opening the present one twice in a row answers it no more than once does.
    const show = button(page, 'Show the present one')
    if (by === 'pointer') {
      await aimed(page, show)
      for (const clickCount of [1, 2, 3]) {
        await page.mouse.down({ clickCount })
        await page.mouse.up({ clickCount })
      }
    } else {
      await show.focus()
      for (let k = 0; k < 3; k++) await page.keyboard.press('Enter')
    }
    await expect(lines(page)).toHaveText(['+The second.'])
    expect(answers).toEqual([])

    if (by === 'pointer') await button(page, 'Accept').click()
    else {
      await button(page, 'Accept').focus()
      await page.keyboard.press('Enter')
    }
    await expect(dialog(page)).toContainText('Version 2, in force since')
    await expect(field(page, 'Rules for everyone')).toHaveValue('The second.')
    expect(answers).toHaveLength(1)
  })
