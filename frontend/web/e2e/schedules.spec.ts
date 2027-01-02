// A project's schedules (page.md 6.1): made, run, paused, changed and deleted on the page (W42),
// suggested by the manager and answered (W43, W44), and their cards (8.1), in real browsers. The
// manager is the made-up harness's: it does what the last word of a run says, and "reply" is a turn
// with an output.
import { project, signIn, type Daemon } from './daemon'
import { enter, expect, idleManager, rewrite, test } from './fixtures'
import { aim, moved, places } from './still'
import type { Page } from '@playwright/test'
import type { ProjectSchedules, ScheduleRule } from '../src/next/api/wire'

// Another zone than any the tests name.
test.use({ timezoneId: 'Asia/Tokyo' })

const view = (page: Page) => page.locator('[data-schedules]')
const row = (page: Page, words: string) => page.locator('[data-schedule]').filter({ hasText: words })
const box = (page: Page, id: string) => page.locator(`[data-suggestion="${id}"]`)
/** The suggestions are drawn whole: also whose they are, which is a read of its own and moves the link after it. */
const named = (page: Page, ids: string[]) => Promise.all(ids.map(id => expect(box(page, id)).toContainText('By managerSee its message')))
/** The project's schedules on a narrow page, where the middle is a place of its own. */
async function narrow(page: Page, d: Daemon, id: string) {
  await page.setViewportSize({ width: 420, height: 860 })
  await signIn(page, d, { path: `/p/${id}?view=schedules` })
  await page.getByRole('navigation', { name: 'Places' }).getByRole('button', { name: 'Work' }).click()
}
const read = (d: Daemon, id: string) => d.api.get<ProjectSchedules>(`/api/projects/${id}/schedules`)
async function make(d: Daemon, id: string, text: string, rule: ScheduleRule = { kind: 'every', minutes: 1440 }) {
  expect((await d.api.post(`/api/projects/${id}/schedules`, { text, rule })).status).toBe(200)
}
/** The manager suggests `text`, and the suggestion waits. */
async function suggest(d: Daemon, id: string, text: string, rule: ScheduleRule = { kind: 'every', minutes: 210 }) {
  const ask = `call POST /api/projects/${id}/schedules/propose ${JSON.stringify({ text, rule, why: `because of ${text.slice(0, 9)}`, replaces: null })}`
  expect((await d.api.post('/api/chat/post', { place: `project:${id}`, to: 'manager', text: ask })).status).toBe(200)
  let s: ProjectSchedules['waiting'][number] | undefined
  await expect.poll(async () => (s = (await read(d, id)).waiting.find(w => w.text === text))).toBeDefined()
  return s!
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
  // A digit on a list, closed or open, finds one of its choices: it is not the page's key, and the draft stays.
  const hours = form.getByLabel(/^Hours$/)
  await hours.press('2')
  await expect(hours).toHaveText('2')
  await hours.click()
  await page.keyboard.press('3')
  await expect(page.getByRole('option', { name: '3', exact: true })).toBeFocused()
  await page.getByRole('option', { name: '3.5', exact: true }).click()
  await expect(form.getByLabel('Instruction to the manager')).toHaveValue('Note the nightly builds.\nThen reply')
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
  await expect(nightly.getByRole('button', { name: 'Run now' })).toBeDisabled()
  await expect(nightly).toContainText('took effect')
  // once: the press and its run's end are both drawn; a retry would wait for what moved to come back.
  expect(await moved(view(page), before)).toEqual([])
  await expect(nightly.getByRole('button', { name: 'Run now' })).toBeEnabled()
  const [one] = (await read(d, id)).items
  expect((await d.api.get<{ messages: { record: { kind: string } | null }[] }>(`/api/chat?place=project:${id}&limit=100`)).messages.filter(m => m.record?.kind === 'schedule')).toHaveLength(1)
  await nightly.getByRole('button', { name: /^Last: / }).click()
  await expect(page).toHaveURL(new RegExp(`view=schedules.*#m-${one!.last!.message}$`))
  await expect(page.locator(`[data-message="${one!.last!.message}"]`)).toBeInViewport()

  // Paused elsewhere while the key is down on Pause: the press is still a pause.
  await nightly.getByRole('button', { name: 'Pause' }).focus()
  await page.keyboard.down(' ')
  expect((await d.api.post(`/api/schedules/${one!.id}/pause`, {})).status).toBe(200)
  await expect(nightly).toContainText('Paused')
  const sent = page.waitForRequest(r => r.method() === 'POST' && /\/(pause|resume)$/.test(r.url()))
  await page.keyboard.up(' ')
  const request = await sent
  expect(request.url()).toMatch(/\/pause$/)
  await expect(nightly.getByRole('button', { name: 'Run now' })).toBeDisabled()
  // By the mouse while it has the focus, which WebKit then takes off it.
  await nightly.getByRole('button', { name: 'Resume' }).focus()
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
  await narrow(page, d, id)
  await expect(row(page, 'over the sea')).toContainText(/Daily at 08:00 \(Etc\/GMT\+4\).*Next: .* 9:00/)
  await change(page, 'over the sea')
  const comes = page.locator('[data-comes-to]')
  await expect(comes).toHaveText(/^Next: .* 9:00/)
  await page.getByLabel('Time', { exact: true }).fill('07:30')
  await expect(comes).toHaveText(/^First run if you save now: .* 8:30/)
  await page.getByLabel('Time', { exact: true }).fill('08:00')
  await expect(comes).toHaveText(/^Next: .* 9:00/)

  // Its words are changed elsewhere and this page still shows the old ones: saving the time leaves them.
  await page.route(u => u.pathname === `/api/projects/${id}/schedules`, r => rewrite(r, (b: ProjectSchedules) => { for (const s of b.items) s.text = 'over the sea' }))
  const [one] = (await read(d, id)).items
  expect((await d.api.post(`/api/schedules/${one!.id}/edit`, { text: 'over the hills' })).status).toBe(200)
  await page.getByLabel('Time', { exact: true }).fill('07:30')
  await page.locator('[data-schedule-form]').getByRole('button', { name: 'Save' }).click()
  await expect(page.locator('[data-schedule-form]')).toBeHidden()
  expect((await read(d, id)).items.map(s => [s.text, s.rule])).toEqual([['over the hills', { kind: 'daily', at: '07:30', zone: 'Etc/GMT+4' }]])
  // A read that is still on its way through the route ends with the page.
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('while a form is being saved, a press on one of its lists opens nothing', async ({ page, d }) => {
  const { id } = await project(d, 'harbor')
  let answer = () => {}
  let held = Promise.resolve()
  await page.route(u => u.pathname === `/api/projects/${id}/schedules`, async r => {
    if (r.request().method() === 'POST') await held
    await r.continue()
  })
  await page.setViewportSize({ width: 1440, height: 900 })
  await signIn(page, d, { path: `/p/${id}?view=schedules` })
  const form = page.locator('[data-schedule-form]')
  for (const [list, kind] of [['Hours', 'Every N hours'], ['Time zone', 'Daily']] as const) {
    await page.getByRole('button', { name: 'Scheduled instruction' }).click()
    await form.getByLabel('Instruction to the manager').fill('Look')
    await form.getByRole('radio', { name: kind }).click()
    held = new Promise(ok => (answer = ok))
    await form.getByRole('button', { name: 'Save' }).click()
    await expect(form.getByRole('button', { name: 'Save' })).toBeDisabled()
    // The mouse itself: a click of Playwright's would wait until the list can be pressed.
    await aim(page, form.getByLabel(list, { exact: true }))
    await page.mouse.down()
    await page.mouse.up()
    await expect(form.getByLabel(list, { exact: true }), list).toHaveAttribute('aria-expanded', 'false')
    await expect(page.getByRole('listbox')).toHaveCount(0)
    answer()
    await expect(form).toBeHidden()
  }
  await page.unrouteAll({ behavior: 'ignoreErrors' })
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
  // once: the deletion and the third schedule are both read by now, and nothing else is on its way.
  expect(await moved(view(page), before)).toEqual([])
  await page.getByRole('button', { name: '1 new' }).click()
  await expect(page.locator('[data-schedule]')).toHaveCount(2)
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('a suggestion is opened by its card, read whole and accepted; one that comes meanwhile moves nothing', async ({ page, d }) => {
  const { id } = await project(d, 'harbor')
  await idleManager(d, id)
  await page.setViewportSize({ width: 1440, height: 900 })
  await signIn(page, d, { path: `/p/${id}` })
  const one = await suggest(d, id, 'Look\u00a0at the issues.\n\nThen reply', { kind: 'daily', at: '08:00', zone: 'Etc/GMT+4' })

  const card = (words: string) => page.locator('[data-card="schedule_suggestion"]').filter({ hasText: words })
  await expect(card('Look')).toContainText('Suggests a scheduled instruction')
  await expect(card('Look')).toContainText('Waits for your answer')
  await card('Look').getByRole('button', { name: 'answer it' }).click()
  await expect(page).toHaveURL(new RegExp(`view=schedules&schedule=${one.id}`))
  await expect(box(page, one.id)).toBeFocused()
  await expect(box(page, one.id).locator('[data-words]')).toHaveText('Look⟨U+00A0⟩at the issues.\n\nThen reply', { useInnerText: true })
  // 08:00 four hours west of Greenwich, in this browser's time.
  await expect(box(page, one.id)).toContainText(/Daily at 08:00 \(Etc\/GMT\+4\).*First run if you accept now: .* 9:00/)

  await named(page, [one.id])
  const placed = await places(view(page))
  const two = await suggest(d, id, 'Count the open requests')
  await expect(view(page).getByRole('button', { name: '1 new' })).toBeVisible()
  await expect(box(page, two.id)).toHaveCount(0)
  // once: all that the second suggestion draws in the view before it is asked for is "1 new".
  expect(await moved(view(page), placed)).toEqual([])

  await box(page, one.id).getByRole('button', { name: 'Accept' }).click()
  await expect(box(page, one.id).getByRole('status')).toHaveText('Accepted')
  await expect(card('Look')).toContainText('Accepted')
  await expect(page.locator(`[data-schedule="${one.id}"]`)).toContainText('Not run yet')
  await view(page).getByRole('button', { name: '1 new' }).click()
  await expect(box(page, two.id)).toContainText('Every 3.5 hours, from when you accept')
  await box(page, two.id).getByRole('button', { name: 'Decline' }).click()
  await expect(box(page, two.id).getByRole('status')).toHaveText('Declined')
  expect((await read(d, id)).items.map(s => s.id)).toEqual([one.id])

  // From their cards, whatever became of them: an answered one is no more the manager's to answer.
  await page.keyboard.press('1')
  await card('Count').getByRole('button', { name: 'see it' }).click()
  await expect(box(page, two.id)).toContainText('Declined')
  await expect(box(page, two.id).getByRole('button', { name: 'Accept' })).toHaveCount(0)
  await card('Look').getByRole('button', { name: 'see it' }).click()
  await expect(page.locator(`[data-schedule="${one.id}"]`)).toBeFocused()
  await page.reload()
  await expect(page.locator(`[data-schedule="${one.id}"]`)).toHaveClass(/picked/)
  await expect(page.locator('[data-suggestion]')).toHaveCount(0)
})

test('a suggestion answered in another window says so in its place', async ({ page, d, browser }) => {
  const { id } = await project(d, 'harbor')
  await idleManager(d, id)
  const one = await suggest(d, id, 'the one')
  const two = await suggest(d, id, 'the two')
  await signIn(page, d, { path: `/p/${id}?view=schedules` })
  await named(page, [one.id, two.id])
  const before = await places(view(page))
  const other = await browser.newContext()
  try {
    const second = await other.newPage()
    await signIn(second, d, { path: `/p/${id}?view=schedules` })
    await box(second, one.id).getByRole('button', { name: 'Decline' }).click()
    await expect(box(second, one.id)).toContainText('Declined')
  } finally {
    await other.close()
  }
  await expect(box(page, one.id).getByRole('status')).toHaveText('Declined')
  await expect(box(page, one.id).getByRole('button', { name: 'Accept' })).toBeDisabled()
  await expect(box(page, two.id).getByRole('status')).toHaveText('Waits for your answer')
  // once: the other window's answer is drawn whole, its word and its buttons turned off.
  expect(await moved(view(page), before)).toEqual([])
})

test('suggestions accepted and rewritten elsewhere move nothing on a narrow page', async ({ page, d }) => {
  const { id } = await project(d, 'harbor')
  await idleManager(d, id)
  const hours = await suggest(d, id, 'the hours')
  const day = await suggest(d, id, 'the day', { kind: 'daily', at: '08:00', zone: 'Etc/GMT+4' })
  const last = await suggest(d, id, 'the last')
  await narrow(page, d, id)
  await expect(box(page, day.id)).toContainText('First run if you accept now')
  await named(page, [hours.id, day.id, last.id])
  const before = await places(view(page))
  for (const s of [hours, day]) {
    expect((await d.api.post(`/api/schedules/${s.id}/accept`, {})).status).toBe(200)
    expect((await d.api.post(`/api/schedules/${s.id}/edit`, { text: 'now\nof\nmany\nlines', rule: { kind: 'every', minutes: 60 } })).status).toBe(200)
    await expect(box(page, s.id).getByRole('status')).toHaveText('Accepted')
  }
  await expect(view(page).getByRole('button', { name: '2 new' })).toBeVisible()
  await expect(box(page, hours.id).locator('[data-words]')).toHaveText('the hours')
  await expect(box(page, last.id).getByRole('button', { name: 'Accept' })).toBeEnabled()
  // once: "2 new" says that the list has both as they were rewritten: what could push the last one down has come.
  expect(await moved(view(page), before)).toEqual([])
})

test('a suggestion that comes moves no choice of the middle, at any width', async ({ page, d }) => {
  const { id } = await project(d, 'harbor')
  await idleManager(d, id)
  await narrow(page, d, id)
  const tabs = page.getByRole('tab')
  const boxes = async () => {
    const all: number[][] = []
    for (let width = 380; width <= 720; width += 20) {
      await page.setViewportSize({ width, height: 860 })
      all.push(await tabs.evaluateAll(all => all.slice(0, 4).flatMap(t => [t.getBoundingClientRect().x, t.getBoundingClientRect().y])))
    }
    return all
  }
  await expect(page.getByRole('tab', { name: 'Schedules', exact: true })).toBeVisible()
  // once: each at the width just set, all of them narrow, where the browser alone lays the tabs out.
  const before = await boxes()
  // Under the project's name where it is narrow, beside it where there is room.
  expect(new Set(before.map(b => b[1])).size).toBe(2)
  await suggest(d, id, 'Count the open requests')
  await expect(page.getByRole('tab', { name: 'Schedules · 1 waiting' })).toBeVisible()
  expect(await boxes()).toEqual(before)
})

// As long as one can be: 2,048 bytes.
for (const [what, text] of [['one unbroken word', `${'w'.repeat(2044)}END.`], ['many lines', `${'w\n'.repeat(1022)}END.`]] as const) {
  test(`the longest suggestion is read to its end before its answer on a narrow page: ${what}`, async ({ page, d }) => {
    const { id } = await project(d, 'harbor')
    await idleManager(d, id)
    const one = await suggest(d, id, text)
    await narrow(page, d, id)
    const accept = box(page, one.id).getByRole('button', { name: 'Accept' })
    await accept.scrollIntoViewIfNeeded()
    await expect.poll(() => box(page, one.id).locator('[data-words]').evaluate(words => {
      const range = document.createRange()
      const node = words.lastChild!
      range.setStart(node, node.textContent!.length - 4)
      range.setEnd(node, node.textContent!.length)
      const end = range.getBoundingClientRect()
      const accept = [...words.closest('[data-suggestion]')!.querySelectorAll('button')].find(b => b.textContent === 'Accept')!
      const inside: string[] = []
      for (let e: Element | null = words; e; e = e.parentElement) if (e.scrollHeight > e.clientHeight + 1 && getComputedStyle(e).overflowY !== 'visible') inside.push(getComputedStyle(e).overflowY)
      return {
        text: words.textContent,
        end: range.toString(),
        /** Where the end is drawn, the words are, and nothing over them. */
        at: document.elementFromPoint(end.x + end.width / 2, end.y + end.height / 2) === words,
        above: end.bottom < accept.getBoundingClientRect().top,
        wide: [...document.querySelectorAll('[data-schedules], [data-schedules] *')].filter(e => getComputedStyle(e).display !== 'inline' && e.scrollWidth > e.clientWidth + 1 && e.checkVisibility({ visibilityProperty: true })).map(e => e.tagName),
        inside,
      }
    })).toEqual({ text, end: 'END.', at: true, above: true, wide: [], inside: ['auto'] })
  })
}

test('a run’s card: the instruction alone; asked back, too late, and taken back after its schedule was deleted', async ({ page, d }) => {
  const { id } = await project(d, 'harbor')
  await idleManager(d, id)
  // A turn that goes on until it is stopped, and a run that waits behind it.
  await make(d, id, 'Work a while.\nhold')
  await make(d, id, 'Work after it.\nreply')
  const last = async (k: number) => (await read(d, id)).items[k]?.last ?? null
  const start = async (k: number, word: string) => {
    expect((await d.api.post(`/api/schedules/${(await read(d, id)).items[k]!.id}/run`, { last: null })).status).toBe(200)
    await expect.poll(async () => (await last(k))?.said.word).toBe(word)
  }
  await start(0, 'in_progress')
  await start(1, 'not_delivered')
  const waits = (await last(1))!.message

  await signIn(page, d, { path: `/p/${id}?view=schedules` })
  const held = row(page, 'Work a while.')
  await held.getByRole('button', { name: /^Last: .* in progress/ }).click()
  const card = (m: string) => page.locator(`[data-message="${m}"] [data-card="schedule"]`)
  const running = card((await last(0))!.message)
  await expect(running).toContainText('Scheduled instruction you put in force')
  await expect(running).toContainText('Work a while.')
  await expect(running).not.toContainText('The instruction:')
  await held.getByRole('button', { name: 'Pause' }).hover()
  await expect(page.getByRole('tooltip')).toContainText('Work from earlier runs goes on.')
  await held.getByRole('button', { name: 'Pause' }).click()
  await expect(running).toContainText('came too late')
  await expect(running.getByRole('button', { name: 'take back' })).toHaveCount(0)

  await row(page, 'Work after it.').getByRole('button', { name: /^Last: .* not delivered/ }).click()
  await expect(card(waits)).toBeInViewport()
  await change(page, 'Work after it.', 'Delete')
  await expect(page.getByRole('dialog')).toContainText('It is asked back, but may still start.')
  await page.getByRole('dialog').getByRole('button', { name: 'Delete' }).click()
  await expect(card(waits)).toContainText(/take-back asked|taken back/)
  await expect(card(waits)).toContainText('taken back')
  await expect(card(waits)).toContainText('Work after it.')
})
