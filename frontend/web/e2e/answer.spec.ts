// The page of one thing to answer or to read (page.md 5.4), in real browsers against the daemon of
// made-up data: each way to it, each kind answered from it, what becomes of it while it is open, and
// its two halves. What a form asks for and sends is in gate.spec.ts and conversation.spec.ts.
import type { Page } from '@playwright/test'
import type { Approval, ProjectRules, TaskOne } from '../src/next/api/wire'
import { project, signIn, type Daemon } from './daemon'
import { asks, expect, idleManager, idleTeamlead, requests, rewrite, says, settled, suggest, test, waits } from './fixtures'
import { moved, places } from './still'

const on = (page: Page, of: string) => page.locator(`[data-answer-page="${of}"]`)
const title = (page: Page) => page.locator('[data-answer-page] h1')
const block = (page: Page, name: 'Input' | 'Output' | 'Message') => page.locator('[data-answer-page]').getByRole('region', { name, exact: true })
const row = (page: Page, kind: string, id: string) => page.locator(`[data-row="${kind}"][data-id="${id}"] .irow`)
/** Signed in, at `path` of this daemon, in the same window. */
async function open(page: Page, d: Daemon, path: string) {
  await signIn(page, d)
  await page.goto(new URL(path, page.url()).href)
}
/** The page of `of` is there, called `says`, and the keyboard is on its title, not in its form. */
async function arrived(page: Page, of: string, says: string | RegExp) {
  await expect(on(page, of)).toBeVisible()
  await expect(title(page)).toHaveText(says)
  await expect(title(page)).toBeFocused()
}
const answers = async (d: Daemon, gate: string) => (await d.api.get<TaskOne>(`/api/tasks/${gate}`)).task.answers ?? []
const messages = async (d: Daemon, intent: string, root: string) => (await d.api.get<{ messages: { id: string; text: string }[] }>(`/api/chat?place=intent:${intent}&root=${root}`)).messages.filter(m => m.id !== root)

test('each way to a gate leads to its page, with the keyboard on its title; the view kept for its intent stays, and its node has its panel', async ({ page, d }) => {
  const g = await waits(d)
  const P = `/p/${g.project}/i/${g.intent}`, its = /^Manual test: try it out, harbor, i\d+#\d+$/
  const url = new RegExp(`/i/${g.intent}\\?view=answer&task=${g.gate}`)
  await open(page, d, P)
  await page.getByRole('tab', { name: 'Code' }).click()
  await page.getByRole('tab', { name: 'Needs you' }).click()
  await row(page, 'gate', g.gate).click()
  await arrived(page, g.gate, its)
  await expect(page).toHaveURL(url)
  // Led there with the mouse the title has no ring, or it looks like a field; by a key it has one.
  await expect(title(page)).toHaveCSS('outline-style', 'none')
  await expect(row(page, 'gate', g.gate), 'the list stays beside it').toBeVisible()
  // The same row again: the keyboard is there again.
  await block(page, 'Output').locator('textarea').focus()
  await row(page, 'gate', g.gate).press('Enter')
  await arrived(page, g.gate, its)
  await expect(title(page)).toHaveCSS('outline-style', 'solid')

  // The intent's own address is the view that was kept.
  await page.locator('[data-level="two"] .picked .row-main').click()
  await expect(page.getByRole('tab', { name: 'Code' })).toHaveAttribute('aria-selected', 'true')
  await page.goBack()
  await arrived(page, g.gate, its)

  // Over the title, the way to its node, with its panel; "answer it" on its card leads back.
  await page.locator('[data-back-to]').click()
  await expect(page.locator(`[data-task-panel="${g.gate}"]`)).toBeVisible()
  await expect(page.locator('[data-answer-page]')).toHaveCount(0)
  await page.getByRole('tab', { name: 'Conversation' }).click()
  await page.locator('aside').last().locator('[data-card="gate"]').getByRole('button', { name: 'answer it' }).click()
  await arrived(page, g.gate, its)
  await expect(title(page)).toHaveCSS('outline-style', 'none')
  // A pasted address.
  await page.goto(new URL(`${P}?view=answer&task=${g.gate}`, page.url()).href)
  await arrived(page, g.gate, its)
  await expect(title(page)).toHaveCSS('outline-style', 'solid')
})

test('of two projects with a gate of the same number and title, its page says which', async ({ page, d }) => {
  const gates = (await d.api.get<{ gates: { task: string; name: string; project: string; title: string }[] }>('/api/needs')).gates
  const two = ['harbor', 'lantern'].map(async name => {
    const { id } = await project(d, name)
    return { name, gate: gates.find(g => g.project === id && g.name === 'i13#15')! }
  })
  const [one, other] = await Promise.all(two)
  expect(other!.gate.title, 'small has the same in both').toBe(one!.gate.title)
  await open(page, d, '/?right=needs')
  for (const { name, gate } of [one!, other!]) {
    await row(page, 'gate', gate.task).click()
    await arrived(page, gate.task, `Manual test: ${gate.title}, ${name}, i13#15`)
    await expect(page.locator('[data-back-to]')).toContainText(`${name} i13#15`)
  }
})

test('a question is answered from its page, once however often the keys are pressed; its blocks are halves of one height', async ({ page, d }) => {
  const b = await idleTeamlead(d)
  const id = await asks(d, b.intent, 'Drop the old format?', 'It takes 2 GB.', ['yes, and reply', 'no, and reply'])
  await page.setViewportSize({ width: 1440, height: 900 })
  await open(page, d, '/?right=needs')
  await row(page, 'question', id).click()
  await arrived(page, id, /^Question: Drop the old format\?, harbor, i\d+$/)
  const input = block(page, 'Input'), output = block(page, 'Output')
  await expect(input.locator('[data-background]')).toHaveText('It takes 2 GB.')
  await expect(input.getByRole('button', { name: 'Add to what it asks' })).toHaveCount(0)
  const box = async (l: typeof input) => (await l.boundingBox())!
  // once: both blocks are drawn.
  const [a, o] = [await box(input), await box(output)]
  expect([Math.round(a.y), Math.round(a.height), Math.round(a.width)]).toEqual([Math.round(o.y), Math.round(o.height), Math.round(o.width)])
  // Nothing of it is answered from the title.
  await page.keyboard.press('ControlOrMeta+Enter')
  await output.getByRole('radio', { name: 'yes, and reply' }).check()
  await output.getByRole('textbox').fill('by Friday, and reply')
  await page.keyboard.press('ControlOrMeta+Enter')
  await page.keyboard.press('ControlOrMeta+Enter')
  await expect(output.locator('[data-answered]')).toBeVisible()
  await expect(output.getByRole('textbox')).toHaveCount(0)
  await expect.poll(async () => (await box(output)).height, 'as high as its form was').toBeGreaterThanOrEqual(o.height - 1)
  const given = async () => (await messages(d, b.intent, id)).filter(m => m.text.startsWith('>')).map(m => m.text)
  await expect.poll(given).toEqual(['> Drop the old format?\n\nyes, and reply\n\nby Friday, and reply'])
})

test('beside the page its conversation goes where it likes, and a reload brings both back; words in the form and in the box stay', async ({ page, d }) => {
  const b = await idleTeamlead(d)
  const id = await asks(d, b.intent, 'Drop the old format?')
  await open(page, d, `/p/${b.project}/i/${b.intent}?view=answer&message=${id}`)
  await arrived(page, id, /^Question: /)
  const talk = page.locator('aside').last(), words = block(page, 'Output').getByRole('textbox')
  await words.fill('in the form')
  await talk.locator('[data-box]').fill('in the channel')
  await talk.locator(`[data-message="${id}"]`).hover()
  await talk.locator(`[data-message="${id}"] [data-reply]`).click()
  await expect(page).toHaveURL(new RegExp(`view=answer&message=${id}&thread=${id}`))
  await expect(words).toHaveValue('in the form')
  await talk.locator('[data-back]').click()
  await expect(page).not.toHaveURL(/thread=/)
  await expect(on(page, id)).toBeVisible()
  await expect(words).toHaveValue('in the form')
  await expect(talk.locator('[data-box]')).toHaveValue('in the channel')
  await page.reload()
  await arrived(page, id, /^Question: /)
  await expect(talk.locator('[data-conversation-title]')).toBeVisible()
})

test('an address that names another intent than its message is put right, and a message that is not there has no page', async ({ page, d }) => {
  const b = await idleTeamlead(d)
  const id = await asks(d, b.intent, 'Drop the old format?')
  const lantern = await project(d, 'lantern')
  await open(page, d, `/p/${lantern.id}/i/${lantern.intents[0]!.id}?view=answer&message=${id}`)
  await arrived(page, id, /, harbor, i\d+$/)
  await expect(page).toHaveURL(new RegExp(`/p/${b.project}/i/${b.intent}\\?view=answer&message=${id}#m-${id}$`))
  await page.goto(new URL(`/p/${b.project}/i/${b.intent}?view=answer&message=0193a000-0000-7000-8000-000000000001`, page.url()).href)
  await expect(page.getByRole('main').getByText('not here')).toBeVisible()
  await expect(title(page)).toHaveCount(0)
})

test('a request is answered from its page: a form with several ticks by the ids of its questions, and one of a kind nobody knows, raw, by its buttons', async ({ page, d }) => {
  const b = await idleTeamlead(d)
  const form = await requests(d, `intent:${b.intent}`, 'teamlead', 'choose')
  const given = async (id: string) => (await d.api.get<{ approval: Approval }>(`/api/approvals/${id}`)).approval.answers.map(a => a.answer ?? a.option)
  await open(page, d, '/?right=needs')
  await row(page, 'approval', form.id).click()
  await arrived(page, form.card, /^Approval: teamlead asks 2 questions, harbor, i\d+$/)
  const output = block(page, 'Output')
  await output.getByRole('radio', { name: /^Red/ }).check()
  const answer = output.getByRole('button', { name: 'Answer', exact: true })
  await expect(answer, 'every one of them is needed').toBeDisabled()
  for (const part of [/^A/, /^B/]) await output.getByRole('checkbox', { name: part }).check()
  await answer.click()
  await expect.poll(() => given(form.id)).toEqual([{ 1: ['Red'], 2: ['A', 'B'] }])
  await expect(answer).toHaveCount(0)

  const other = await requests(d, `intent:${(await idleTeamlead(d)).intent}`, 'teamlead', 'unknown')
  await page.reload()
  await row(page, 'approval', other.id).click()
  await arrived(page, other.card, /^Approval: teamlead\s+hologram, harbor, i\d+$/)
  await expect(block(page, 'Input').locator('pre').first()).toHaveText('project the hologram')
  await expect(block(page, 'Input').locator('pre', { hasText: 'item/hologram/requestApproval' })).toBeVisible()
  await output.getByRole('button', { name: 'decline' }).click()
  await expect.poll(() => given(other.id)).toEqual(['decline'])
  await expect(output.locator('[data-options]')).toHaveCount(0)
})

test('"Add to what it asks" opens at the foot of the Input: what is begun there is in the panel too, and sent it stands above, the form where it was and nothing answered', async ({ page, d }) => {
  const g = await waits(d)
  await page.setViewportSize({ width: 1440, height: 900 })
  await open(page, d, `/p/${g.project}/i/${g.intent}?view=answer&task=${g.gate}`)
  const input = block(page, 'Input'), output = block(page, 'Output')
  const add = (scope: typeof input) => scope.locator('form[data-add="task"]')
  await settled(page)
  const before = await places(output)
  await input.getByRole('button', { name: 'Add to what it asks' }).click()
  await expect(add(input).locator('textarea')).toBeFocused()
  await page.keyboard.type('On a phone too.')
  const chosen = page.waitForEvent('filechooser')
  await add(input).getByRole('button', { name: 'Add files' }).click()
  await (await chosen).setFiles({ name: 'phone.txt', mimeType: 'text/plain', buffer: Buffer.from('small') })
  await expect(add(input)).toContainText('phone.txt')
  // once: the same form, still.
  expect(await moved(output, before)).toEqual([])
  await page.locator('[data-back-to]').click()
  const panel = page.locator(`[data-task-panel="${g.gate}"]`)
  await expect(add(panel).locator('textarea')).toHaveValue('On a phone too.')
  await expect(add(panel)).toContainText('phone.txt')
  await page.goBack()
  await expect(add(input).locator('textarea')).toHaveValue('On a phone too.')
  await add(input).getByRole('button', { name: 'Add', exact: true }).click()
  await expect(add(input)).toHaveCount(0)
  await expect(input).toContainText('On a phone too.')
  await expect(input.getByRole('button', { name: 'Add to what it asks' })).toBeVisible()
  // once: the addition is recorded, and it is no answer.
  expect(await answers(d, g.gate)).toEqual([])
})

for (const words of ['', 'wait for me'])
  test(`a gate answered elsewhere while its page is open, with ${words ? 'words' : 'nothing'} in its form: the answer stands where the form was, ${words ? 'under it what was being written' : 'and nothing moves'}; nothing more can be added`, async ({ page, d }) => {
    const g = await waits(d)
    await page.setViewportSize({ width: 1440, height: 900 })
    await open(page, d, `/p/${g.project}/i/${g.intent}?view=answer&task=${g.gate}`)
    const input = block(page, 'Input'), output = block(page, 'Output')
    await output.locator('textarea').fill(words)
    await settled(page)
    const tops = () => page.locator('[data-answer-page] section').evaluateAll(s => s.map(e => Math.round(e.getBoundingClientRect().top)))
    // once: where the blocks stand before anything arrives.
    const at = await tops()
    expect((await d.api.post(`/api/tasks/${g.gate}/answer`, { result: 'done', text: 'Fine on mine.' })).status).toBe(200)
    await expect(output.locator('[data-answer="confirmed"]')).toContainText('Fine on mine.')
    await expect(output.getByRole('button', { name: 'Answer', exact: true })).toHaveCount(0)
    await expect(input.getByRole('button', { name: 'Add to what it asks' })).toBeHidden()
    if (words) await expect(output.locator('textarea')).toHaveValue(words)
    else {
      await expect(output.getByRole('radio')).toHaveCount(0)
      // once: the answer is drawn, and the blocks are where they were.
      expect(await tops()).toEqual(at)
    }
    // Opened after that, it has no such line.
    await page.reload()
    await expect(output.locator('[data-answer="confirmed"]')).toBeVisible()
    await expect(input.locator('[data-foot]')).toHaveCount(0)
  })

test('a question while its page is open: taken back it has its form again, settled or over it has none, and what was being written stays', async ({ page, d }) => {
  const b = await idleTeamlead(d)
  const id = await asks(d, b.intent, 'Drop the old format?')
  await open(page, d, `/p/${b.project}/i/${b.intent}?view=answer&message=${id}`)
  const output = block(page, 'Output'), answer = output.getByRole('button', { name: 'Answer', exact: true })
  await expect(answer).toBeVisible()
  // The teamlead is in a turn that does not end: what is sent waits for it.
  await d.api.post('/api/chat/post', { place: `intent:${b.intent}`, to: 'teamlead', text: 'hold' })
  await expect.poll(async () => (await d.api.get<{ agent: { state: string } }>(`/api/agents/${b.lead}`)).agent.state).toBe('working')
  await output.getByRole('radio', { name: 'yes' }).check()
  await output.getByRole('textbox').fill('by Friday')
  await answer.click()
  await output.locator('[data-take-back="offered"]').click()
  await expect(answer).toBeEnabled()
  await expect(output.getByRole('radio', { name: 'yes' })).toBeChecked()
  await expect(output.getByRole('textbox')).toHaveValue('by Friday')

  // How it ended is the service's word on its card: the turn that is held ends for neither.
  let state: 'settled' | 'over' = 'settled'
  await page.route(u => u.pathname === `/api/messages/${id}`, r => rewrite(r, x => { x.message.record.question.state = state }))
  const again = async () => expect((await d.api.post('/api/chat/post', { place: `intent:${b.intent}`, text: 'a note' })).status).toBe(200)
  for (const [now, says] of [['settled', 'Settled by teamlead'], ['over', 'No longer asked']] as const) {
    state = now
    await again()
    await expect(output.locator(`[data-ended="${now}"]`)).toContainText(says)
    await expect(answer).toHaveCount(0)
    await expect(output.locator('[data-left]')).toContainText('by Friday')
  }
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('a gate of an intent that ends while its page is open: why it takes no answer, with what was being written', async ({ page, d }) => {
  const g = await waits(d)
  let abandoned = false
  await page.route(`**/api/intents/${g.intent}`, r => rewrite(r, b => { if (abandoned) b.intent.state = 'abandoned' }))
  await open(page, d, `/p/${g.project}/i/${g.intent}?view=answer&task=${g.gate}`)
  const input = block(page, 'Input'), output = block(page, 'Output')
  await output.locator('textarea').fill('the page is blank')
  await input.getByRole('button', { name: 'Add to what it asks' }).click()
  await page.keyboard.type('On a phone too.')
  abandoned = true
  expect((await d.api.post(`/api/intents/${g.intent}/edit`, { goal: 'A goal changed.' })).status).toBe(200)
  await expect(output.getByRole('button', { name: 'Discard' })).toBeVisible()
  await expect(output.locator('textarea')).toHaveValue('the page is blank')
  await expect(output.getByRole('button', { name: 'Answer', exact: true })).toHaveCount(0)
  await expect(input.locator('form[data-add="task"] textarea')).toHaveValue('On a phone too.')
  await expect(input.getByRole('button', { name: 'Add', exact: true })).toHaveCount(0)
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('a change of the rules on its page belongs to its proposal: replaced, it has no button; the one that waits is accepted there, or edited in the rules window', async ({ page, d }) => {
  const { id } = await project(d, 'harbor')
  await idleManager(d, id)
  await suggest(d, id, 'leads', 0, 'The first.')
  const waiting = async () => (await d.api.get<{ rules: { message: string }[] }>('/api/needs')).rules[0]!.message
  const first = await waiting()
  await open(page, d, '/?right=needs')
  await row(page, 'rules', first).or(page.locator('[data-row="rules"] .irow')).first().click()
  await arrived(page, first, 'Rules: Change the rules for running the work, harbor')
  const input = block(page, 'Input'), output = block(page, 'Output')
  await expect(input).toContainText('because of 1')
  await expect(input.locator('[data-line]')).toHaveText(['+The first.'])
  await suggest(d, id, 'leads', 1, 'The second.')
  await expect(output).toContainText('no longer waits')
  await expect(output.getByRole('button')).toHaveCount(0)
  await expect(input).toContainText('because of 1')

  const second = await waiting()
  await page.goto(new URL(`/p/${id}?view=answer&message=${second}`, page.url()).href)
  await arrived(page, second, /^Rules: /)
  await output.getByRole('button', { name: 'Edit' }).click()
  const window = page.getByRole('dialog', { name: 'Rules of harbor' })
  await expect(window.getByRole('tab', { name: 'Running the work' })).toHaveAttribute('aria-selected', 'true')
  await window.getByRole('button', { name: 'Close' }).click()
  await output.getByRole('button', { name: 'Accept' }).click()
  await expect(output).toContainText('no longer waits')
  expect((await d.api.get<ProjectRules>(`/api/projects/${id}/rules`)).items.find(r => r.audience === 'leads')!.text).toBe('The second.')
})

test('a report opened is read; the newest of two opened leaves the older one unread', async ({ page, d }) => {
  const b = await idleTeamlead(d)
  const unread = async () => (await d.api.get<{ items: { id: string; pos: number; text: string }[] }>(`/api/unread?place=intent:${b.intent}`)).items
  const upto = (await unread()).at(-1)?.pos
  if (upto !== undefined) await d.api.post('/api/chat/read', { place: `intent:${b.intent}`, upto })
  await expect.poll(async () => (await unread()).length).toBe(0)
  const tell = (text: string) => says(d, b.intent, '/api/chat/post', { place: `intent:${b.intent}`, to: 'human', text })
  await tell('The port is done. Nothing is left.')
  await expect.poll(async () => (await unread()).length).toBe(1)
  await tell('## The tests are green\n\nAll of them.')
  await expect.poll(async () => (await unread()).length).toBe(2)
  // once: two messages, which do not change.
  const [older, newer] = (await unread()).map(m => m.id) as [string, string]
  await open(page, d, '/?right=needs')
  await row(page, 'message', newer).click()
  await arrived(page, newer, /^Message: The tests are green, harbor, i\d+$/)
  await expect(block(page, 'Message')).toContainText('All of them.')
  await settled(page)
  // once: what is still so after the wait.
  expect((await unread()).map(m => m.id)).toContain(older)
  await row(page, 'message', older).click()
  await arrived(page, older, /^Message: The port is done\., harbor, i\d+$/)
  await expect.poll(async () => (await unread()).length).toBe(0)
})

for (const width of [1440, 1280, 1024, 375])
  test(`at ${width} px the blocks stand as the middle has the room, and nothing is wider than it; narrow, the Output is at the foot and covers nothing the keyboard goes to`, async ({ page, d }) => {
    const text = Array.from({ length: 40 }, (_, k) => `${k + 1}. What speaks for it, and what against it, in a line of its own.`).join('\n')
    const g = await waits(d, { text })
    await page.setViewportSize({ width, height: 800 })
    await open(page, d, `/p/${g.project}/i/${g.intent}?view=answer&task=${g.gate}`)
    await arrived(page, g.gate, /^Manual test: /)
    const input = block(page, 'Input'), output = block(page, 'Output')
    await expect(input.getByRole('listitem')).toHaveCount(40)
    const box = async (l: typeof input) => (await l.boundingBox())!
    const view = on(page, g.gate)
    // once: the page is drawn whole.
    const [a, o, v] = [await box(input), await box(output), await box(view)]
    await expect.poll(() => view.evaluate(e => e.scrollWidth - e.clientWidth)).toBe(0)
    if (v.width >= 560) {
      expect(Math.round(o.y)).toBe(Math.round(a.y))
      expect(Math.round(o.height)).toBe(Math.round(a.height))
      expect(Math.abs(o.width - a.width)).toBeLessThan(1)
    } else {
      expect(o.width).toBeCloseTo(a.width, 0)
      expect(Math.round(o.y + o.height), 'at the foot of the middle').toBe(Math.round(v.y + v.height))
      await expect(output.getByRole('button', { name: 'Answer', exact: true })).toBeInViewport({ ratio: 1 })
      const add = input.getByRole('button', { name: 'Add to what it asks' })
      await add.focus()
      await expect.poll(async () => (await box(add)).y + (await box(add)).height - (await box(output)).y).toBeLessThanOrEqual(0)
    }
  })
