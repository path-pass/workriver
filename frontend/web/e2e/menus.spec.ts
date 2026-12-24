// An open menu keeps its items (page.md 10): what the page reads while it is open does not
// change them, so the act aimed at is the act done. An agent's line holds still while a button
// of it is pressed. The mouse is moved, pressed and released by itself: a locator's click would
// look for the item again wherever it went.
import type { Locator, Page } from '@playwright/test'
import { project, signIn, type Daemon } from './daemon'
import { enter, expect, fixedTest, idleTeamlead, pick, rewrite, row, test } from './fixtures'

const WITH = ['edit', 'start_again', 'abandon', 'supersede', 'split']
const WITHOUT = ['edit', 'abandon', 'supersede', 'split']

/** Moves the mouse to the middle of `target` as it is drawn now. */
async function aim(page: Page, target: Locator) {
  const b = (await target.boundingBox())!
  await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2)
}

const item = (page: Page, name: string) => page.locator('[data-slot="popover-content"]').getByRole('button', { name, exact: true })

/** Opens i13's menu offering `before`; `change` offers `after` and returns once the page has drawn it. */
async function menuOf13(page: Page, d: Daemon, before: string[], after: string[]) {
  const { id } = (await project(d, 'harbor')).intent(13)
  const changed = 'the row was read again'
  await page.route('**/api/projects/*/sidebar', r =>
    rewrite(r, body => {
      const i = body.items.find((x: { no: number }) => x.no === 13)
      i.shown = { word: 'under_way' }
      i.acts = i.title === changed ? after : before
    }),
  )
  await enter(page, d, 'harbor')
  await pick(page, 'i13')
  await row(page, 'i13').getByRole('button', { name: 'Actions of i13' }).click()
  await expect(item(page, 'Split…')).toBeVisible()
  return async () => {
    expect((await d.api.post(`/api/intents/${id}/edit`, { title: changed })).status).toBe(200)
    await expect(row(page, 'i13')).toContainText(changed)
  }
}

for (const [what, before, after] of [
  ['leaves', WITH, WITHOUT],
  ['comes', WITHOUT, WITH],
] as const)
  for (const pressed of [true, false])
    fixedTest(`an item above ${what} ${pressed ? 'while the mouse is pressed' : 'just before the press'}: the act aimed at is the act done`, async ({ page, d }) => {
      const change = await menuOf13(page, d, [...before], [...after])
      // The last item, so that a menu one item shorter has nothing there; one in the middle, so that another act takes its place.
      const [name, dialog] = pressed ? ['Split…', 'Split from i13'] : ['Supersede…', 'Supersede i13']
      await aim(page, item(page, name!))
      if (pressed) await page.mouse.down()
      await change()
      if (!pressed) await page.mouse.down()
      await page.mouse.up()
      await expect(page.getByRole('dialog').filter({ has: page.getByRole('heading') })).toHaveAccessibleName(dialog!)
      await page.unrouteAll({ behavior: 'ignoreErrors' })
    })

test('an act the intent stopped offering while its menu was open is still sent, and its refusal shown in place', async ({ page, d }) => {
  // A teamlead that runs is refused a start.
  await expect.poll(async () => {
    const h = await project(d, 'harbor')
    const { items } = await d.api.get(`/api/agents?project=${h.id}&intent=${h.intent(13).id}&state=live`)
    return items.some((a: { role: string; generation: number; state: string }) => a.role === 'teamlead' && a.generation > 1 && (a.state === 'idle' || a.state === 'working'))
  }).toBe(true)
  const change = await menuOf13(page, d, WITH, WITHOUT)
  await change()
  const answered = page.waitForResponse(r => r.request().method() === 'POST' && r.url().endsWith('/start-again'))
  await item(page, 'Start again').click()
  expect((await answered).status()).toBe(422)
  await expect(row(page, 'i13').getByRole('alert')).not.toBeEmpty()
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

// What waited is taken: the line under the state says so, or goes, and the button would move up.
for (const [what, held, by] of [
  ['is being taken', true, 'mouse'],
  ['is gone', false, 'mouse'],
  ['is gone', false, 'Space'],
] as const)
  test(`the last waiting message ${what} while stop is pressed (${by}): the stop is sent, and the line then says the new state`, async ({ page, d }) => {
    const b = await idleTeamlead(d)
    const other = crypto.randomUUID()
    let waiting = 1
    await page.route('**/api/agents?*', r =>
      rewrite(r, body => {
        const lead = body.items.find((a: { id: string }) => a.id === b.lead)
        if (!lead) return
        Object.assign(lead, { orders: [], state: 'working', situation: { row: 'working' }, turn: 7, waits: { held: waiting === 0 && held ? { message: 'm', since: new Date().toISOString(), behind: 0 } : null, waiting } })
        // Another line of the same answer, not pressed: it says when that answer is drawn.
        body.items.push({ ...lead, id: other, role: 'worker', name: waiting ? 'one waits' : 'none waits' })
      }),
    )
    await signIn(page, d)
    await page.goto(`${d.origin}/p/${b.project}/i/${b.intent}?view=agents`)
    const line = page.locator(`li[data-agent="${b.lead}"]`)
    await expect(line.locator('[data-waiting]')).toBeVisible()
    const stop = line.locator('[data-act="stop"]')
    if (by === 'mouse') {
      await aim(page, stop)
      await page.mouse.down()
    } else {
      await stop.focus()
      await page.keyboard.down('Space')
    }
    waiting = 0
    // Any message to the teamlead makes the page read its agents again.
    expect((await d.api.post('/api/chat/post', { place: `intent:${b.intent}`, to: `agent:${b.lead}`, text: 'a change' })).status).toBe(200)
    await expect(page.locator(`li[data-agent="${other}"]`)).toContainText('none waits')
    const sent = page.waitForRequest(r => r.method() === 'POST' && r.url().endsWith(`/api/agents/${b.lead}/stop`))
    await (by === 'mouse' ? page.mouse.up() : page.keyboard.up('Space'))
    expect((await sent).postDataJSON()).toMatchObject({ turn: 7 })
    await expect(line.locator('[data-waiting]')).toHaveCount(0)
    await page.unrouteAll({ behavior: 'ignoreErrors' })
  })
