// An open menu keeps its items (page.md 10): what the page reads while it is open does not
// change them, so the act aimed at is the act done. A press on an agent's line does what was
// pressed, whatever the line says by its release (still.spec.ts has the rule for every control). The mouse is moved, pressed and released by itself: a locator's click would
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

/** The teamlead's line as `lead` says it is, read again by `again`: another line, never pressed, says when that answer is drawn. */
async function teamleadLine(page: Page, d: Daemon, lead: () => object) {
  const b = await idleTeamlead(d)
  const other = crypto.randomUUID()
  let reading = 1
  await page.route('**/api/agents?*', r =>
    rewrite(r, body => {
      const a = body.items.find((a: { id: string }) => a.id === b.lead)
      if (!a) return
      Object.assign(a, { orders: [], state: 'working', situation: { row: 'working' }, turn: 7, waits: { held: null, waiting: 1 } }, lead())
      body.items.push({ ...a, id: other, role: 'worker', name: `reading ${reading}` })
    }),
  )
  await signIn(page, d)
  const shown = async () => {
    await page.goto(`${d.origin}/p/${b.project}/i/${b.intent}?view=agents`)
    await expect(line.locator('[data-act="stop"]')).toBeVisible()
  }
  const line = page.locator(`li[data-agent="${b.lead}"]`)
  const again = async () => {
    reading++
    // Any message to the teamlead makes the page read its agents again.
    expect((await d.api.post('/api/chat/post', { place: `intent:${b.intent}`, to: `agent:${b.lead}`, text: 'a change' })).status).toBe(200)
    await expect(page.locator(`li[data-agent="${other}"]`)).toContainText(`reading ${reading}`)
  }
  const sent: unknown[] = []
  page.on('request', r => void (r.method() === 'POST' && r.url().endsWith(`/api/agents/${b.lead}/stop`) && sent.push(r.postDataJSON())))
  const stopped = () => page.waitForRequest(r => r.method() === 'POST' && r.url().endsWith(`/api/agents/${b.lead}/stop`)).then(r => r.postDataJSON())
  return { line, other: page.locator(`li[data-agent="${other}"]`), stop: line.locator('[data-act="stop"]'), shown, again, stopped, sent }
}

// What waited is taken while the stop is pressed.
for (const [what, held, by] of [
  ['is being taken', true, 'mouse'],
  ['is gone', false, 'mouse'],
  ['is gone', false, 'Space'],
] as const)
  test(`the last waiting message ${what} while stop is pressed (${by}): the stop is sent, and the line then says the new state`, async ({ page, d }) => {
    let waiting = 1
    const { line, stop, shown, again, stopped } = await teamleadLine(page, d, () => ({ waits: { held: waiting === 0 && held ? { message: 'm', since: new Date().toISOString() } : null, waiting } }))
    await shown()
    await expect(line.locator('[data-act="waiting"]')).toBeVisible()
    if (by === 'mouse') {
      await aim(page, stop)
      await page.mouse.down()
    } else {
      await stop.focus()
      await page.keyboard.down('Space')
    }
    waiting = 0
    await again()
    const sent = stopped()
    await (by === 'mouse' ? page.mouse.up() : page.keyboard.up('Space'))
    expect(await sent).toMatchObject({ turn: 7 })
    await expect(line.locator('[data-act="waiting"]')).toHaveCount(0)
    await page.unrouteAll({ behavior: 'ignoreErrors' })
  })

// The next turn begins while turn 7's stop is pressed, and something else of the page happens too.
for (const [what, by, begin, meanwhile] of [
  ['the focus leaves "close"', 'mouse', (l: Locator) => l.locator('[data-act="close"]').focus(), async () => {}],
  ['Shift is let go', 'mouse', async () => {}, (p: Page) => p.keyboard.press('Shift')],
  ['Shift is let go', 'Space', async () => {}, (p: Page) => p.keyboard.press('Shift')],
  ['another pointer is let go', 'mouse', async () => {}, (p: Page) => p.locator('body').dispatchEvent('pointerup', { pointerType: 'pen', pointerId: 37, button: 0 })],
] as const)
  test(`stop pressed on a turn names that turn: ${what} (${by})`, async ({ page, d }) => {
    let turn = 7
    const { line, stop, shown, again, stopped } = await teamleadLine(page, d, () => ({ generation: 2, turn }))
    await shown()
    await begin(line)
    if (by === 'mouse') {
      await aim(page, stop)
      await page.mouse.down()
    } else {
      await stop.focus()
      await page.keyboard.down('Space')
    }
    await meanwhile(page)
    turn = 8
    await again()
    // The line is not held: it says what is so while the button is down.
    await expect(line.locator('[data-says]')).toContainText('turn 8')
    const sent = stopped()
    await (by === 'mouse' ? page.mouse.up() : page.keyboard.up('Space'))
    expect(await sent).toEqual({ generation: 2, turn: 7 })
    await page.unrouteAll({ behavior: 'ignoreErrors' })
  })

// Space is held on "close" when the mouse presses "stop": the page's two presses overlap. Tab
// takes the focus from the button in a browser that gave it the focus, and that ends the press;
// where the press goes on, it names the turn that was pressed.
for (const tabs of [0, 2, 3])
  test(`of two presses that overlap, the mouse's names the turn it was pressed on, after ${tabs} Tabs`, async ({ page, d }) => {
    let turn = 7
    const { line, stop, shown, again, sent } = await teamleadLine(page, d, () => ({ generation: turn - 5, turn }))
    await shown()
    await line.locator('[data-act="close"]').focus()
    await page.keyboard.down('Space')
    await aim(page, stop)
    await page.mouse.down()
    for (let i = 0; i < tabs; i++) await page.keyboard.press('Tab')
    turn = 8
    await again()
    await page.keyboard.up('Space')
    turn = 9
    await again()
    await expect(line.locator('[data-says]')).toContainText('turn 9')
    await page.mouse.up()
    // A later change is drawn: whatever the release did is done.
    turn = 10
    await again()
    await expect(line.locator('[data-says]')).toContainText('turn 10')
    if (tabs === 0) await expect.poll(() => sent).toEqual([{ generation: 2, turn: 7 }])
    // once: read after the page drew a later change.
    expect(sent.filter(x => (x as { turn: number }).turn !== 7)).toEqual([])
    await expect(page.getByRole('dialog')).toHaveCount(0)
    await page.unrouteAll({ behavior: 'ignoreErrors' })
  })

for (const key of ['Space', 'Enter'])
  test(`${key} acts on another line while the mouse holds this one`, async ({ page, d }) => {
    const { other, stop, shown, sent } = await teamleadLine(page, d, () => ({}))
    await shown()
    await aim(page, stop)
    await page.mouse.down()
    await other.locator('[data-act="stop"]').focus()
    const id = await other.getAttribute('data-agent')
    const asked = page.waitForRequest(r => r.method() === 'POST' && r.url().endsWith(`/api/agents/${id}/stop`))
    await page.keyboard.press(key)
    await asked
    expect(sent).toEqual([])
    await page.mouse.up()
    await page.unrouteAll({ behavior: 'ignoreErrors' })
  })

test('Enter after a press a context menu took stops the turn the line says', async ({ page, d }) => {
  let turn = 7
  const { line, stop, shown, again, sent } = await teamleadLine(page, d, () => ({ generation: turn - 5, turn }))
  await shown()
  await stop.focus()
  await page.keyboard.down('Space')
  turn = 8
  await again()
  await aim(page, line.locator('[data-act="close"]'))
  await page.mouse.down({ button: 'right' })
  await page.mouse.up({ button: 'right' })
  await page.keyboard.press('Escape')
  await expect(line.locator('[data-says]')).toContainText('turn 8')
  await line.locator('[data-act="close"]').focus()
  await page.keyboard.up('Space')
  await stop.focus()
  await page.keyboard.press('Enter')
  await expect.poll(() => sent).toEqual([{ generation: 3, turn: 8 }])
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('"may be stuck" appears while stop is pressed, and moves nothing: the stop is sent', async ({ page, d }) => {
  const start = Date.now()
  const { line, stop, shown, again, stopped } = await teamleadLine(page, d, () => ({ waits: { held: { message: 'm', since: new Date(start - 29_000).toISOString() }, waiting: 0 } }))
  await page.clock.setFixedTime(start)
  await shown()
  await expect(line.locator('[data-stuck]')).toHaveCount(0)
  await aim(page, stop)
  await page.mouse.down()
  await page.clock.setFixedTime(start + 1500)
  await again()
  await expect(line.locator('[data-stuck]')).toBeVisible()
  const sent = stopped()
  await page.mouse.up()
  expect(await sent).toMatchObject({ turn: 7 })
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('stop names its hint while something waits, and none otherwise', async ({ page, d }) => {
  let waiting = 0
  const { line, stop, shown, again } = await teamleadLine(page, d, () => ({ waits: { held: null, waiting } }))
  await shown()
  // Closed or open, what the button names is on the page.
  const hint = () => stop.evaluate(b => (b.hasAttribute('aria-describedby') ? (document.getElementById(b.getAttribute('aria-describedby')!)?.textContent ?? 'missing') : 'none'))
  await stop.focus()
  await expect(stop).toBeFocused()
  await page.evaluate(() => new Promise(ok => requestAnimationFrame(() => requestAnimationFrame(ok))))
  // once: two frames after the focus, there is still none.
  expect(await hint()).toBe('none')
  await line.locator('[data-pick]').focus()
  waiting = 1
  await again()
  await expect(line.locator('[data-act="waiting"]')).toBeVisible()
  await stop.focus()
  let named = ''
  await expect.poll(async () => (named = await hint())).not.toBe('none')
  // once: the first it named, which passed above.
  expect(named).not.toBe('missing')
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})
