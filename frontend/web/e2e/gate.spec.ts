// A gate answered on its page (page.md 5.4) and in its panel (5.1a), in real browsers against the
// daemon of made-up data: from its row in "needs you", with a note and a pasted picture, taken back once and sent
// again; what the service holds then, and what is left of it on the right.
import type { Locator, Page } from '@playwright/test'
import type { Agent, GateAnswer, LineCode, LineDiff, TaskRow } from '../src/next/api/wire'
import { codeLine, copied, makeRepository } from './code'
import { signIn, type Daemon } from './daemon'
import { expect, idleTeamlead, pressOutside, rewrite, settled, test, waits, workersStopped } from './fixtures'
import { moved, places } from './still'

const PNG = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg=='

interface Whole {
  task: { state: string; result: string | null; thread_root: string; answers: { result: string; text: string | null; files?: { id: string; name: string; mime: string }[]; said?: { agent: string } }[] }
}

/** A picture pasted into the note, as the browser hands one over. */
const paste = (page: Page) =>
  page.locator('[data-gate-form] textarea').evaluate((area, png) => {
    const e = new Event('paste', { bubbles: true, cancelable: true })
    const file = new File([Uint8Array.from(atob(png), c => c.charCodeAt(0))], 'blank.png', { type: 'image/png' })
    Object.defineProperty(e, 'clipboardData', { value: { files: [file] } })
    area.dispatchEvent(e)
  }, PNG)

test('from "needs you" to its page: a note and a pasted picture, taken back, sent again, recorded once', async ({ page, d }) => {
  const g = await waits(d)
  const posts: string[] = []
  page.on('request', r => r.method() === 'POST' && r.url().endsWith('/answer') && posts.push(r.url()))
  await page.setViewportSize({ width: 1440, height: 900 })
  await signIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/?right=needs`)
  const row = page.locator(`[data-row="gate"][data-id="${g.gate}"]`)
  await expect(row.getByRole('button')).toHaveCount(1)
  await row.getByRole('button').click()
  const panel = page.locator(`[data-answer-page="${g.gate}"]`)
  await expect(panel.getByRole('region', { name: 'Input' }).locator('pre')).toContainText('npm start')
  await expect(row, 'the list stays beside it').toBeVisible()

  const form = panel.locator('[data-gate-form]')
  await form.getByRole('radio', { name: 'Needs changes' }).click()
  await form.getByRole('button', { name: 'Answer', exact: true }).click()
  await expect(form.getByRole('alert')).toBeVisible()
  await expect(form.locator('textarea')).toBeFocused()
  await form.locator('textarea').fill('the page is blank')
  await paste(page)
  const picture = form.getByRole('button', { name: 'Open blank.png' }).locator('img')
  await expect(picture).toBeVisible()
  await expect.poll(() => picture.evaluate(i => (i as HTMLImageElement).naturalWidth)).toBe(1)
  await form.getByRole('button', { name: 'Answer', exact: true }).click()
  await panel.getByRole('button', { name: 'Undo' }).click()
  await expect(form.locator('textarea')).toHaveValue('the page is blank')
  await expect(picture).toBeVisible()
  // The keys that answer, pressed in the picture opened over the form, are not the form's.
  await picture.click()
  const viewer = page.locator('[data-viewer]')
  await viewer.locator('[tabindex="0"]').focus()
  await page.keyboard.press('ControlOrMeta+Enter')
  await expect(form, 'no answer stands in its place').toBeVisible()
  await viewer.getByRole('button', { name: 'Close' }).click()
  await expect(viewer).toHaveCount(0)
  await expect(form.locator('textarea')).toHaveValue('the page is blank')
  await expect(picture).toBeVisible()
  // Its panel in the flow has the same words, and kept them for the page.
  await panel.locator('[data-back-to]').click()
  await expect(page.locator(`.react-flow__node[data-id="${g.gate}"]`)).toBeVisible()
  await expect(page.locator(`[data-task-panel="${g.gate}"] [data-gate-form] textarea`)).toHaveValue('the page is blank')
  await page.goBack()
  await expect(form.locator('textarea')).toHaveValue('the page is blank')
  // once: nothing was sent before the last press.
  expect(posts).toEqual([])

  await form.getByRole('button', { name: 'Answer', exact: true }).click()
  await expect(form).toHaveCount(0)
  const whole = async () => (await d.api.get<Whole>(`/api/tasks/${g.gate}`)).task
  await expect.poll(async () => (await whole()).state, { timeout: 15_000 }).toBe('answered')
  const t = await whole()
  // once: an answer recorded does not change.
  expect(t.answers.map(a => [a.result, a.text, a.files?.map(f => [f.name, f.mime])])).toEqual([['problem', 'the page is blank', [['blank.png', 'image/png']]]])
  // once: the answer is recorded, and the form that sends one is gone.
  expect(posts).toHaveLength(1)
  const answer = panel.locator('[data-answer="confirmed"]')
  await expect(answer).toContainText('Needs changes')
  await expect(answer).toContainText('the page is blank')
  await expect(answer).toContainText('To the teamlead:')
  await expect(answer.locator('[data-files] img')).toBeVisible()
  await expect(row).toContainText('no longer waits')

  // Its thread: one line each, no form and no picture there.
  await page.goto(`${new URL(page.url()).origin}/p/${g.project}/i/${g.intent}?task=${g.gate}`)
  const thread = page.locator('aside').last()
  await expect(thread.locator('[data-card="gate"] [data-head-line]')).toContainText('answered: Needs changes')
  // The message that tells the teamlead is workriver's to an agent: hidden until asked for.
  await thread.getByRole('switch', { name: 'Shown: agent → agent, workriver → agent' }).click()
  await expect(thread.locator('[data-card="gate_answered"] [data-head-line]')).toContainText('answered: Needs changes')
  await expect(thread.locator('[data-files], [data-gate-form]')).toHaveCount(0)
})

test('a choice before a design under way sends the answer to its designer', async ({ page, d }) => {
  const { project, intent, line } = await idleTeamlead(d)
  await workersStopped(d, { project, id: intent })
  const path = `/api/intents/${intent}/tasks`
  const call = async (url: string, body: object, to = 'teamlead') =>
    expect((await d.api.post('/api/chat/post', { place: `intent:${intent}`, to, text: `call POST ${url} ${JSON.stringify(body)}` })).status).toBe(200)
  const find = async (title: string) => (await d.api.get<{ items: TaskRow[] }>(path)).items.find(t => t.title === title)
  const title = 'Design the export'
  await call(path, { title, line, kind: 'design', text: 'Describe the file format.' })
  await expect.poll(async () => (await find(title))?.state).toBe('todo')
  const design = (await find(title))!.id
  const worker = async () => (await d.api.get<{ items: Agent[] }>(`/api/agents?project=${project}&intent=${intent}&state=live`)).items.find(a => a.name === 'worker-1')!
  const { id: designer, name } = await worker()
  await call(`/api/agents/${designer}/resume`, {})
  await expect.poll(async () => (await worker()).state).toBe('idle')
  await call(`/api/tasks/${design}/assign`, { agent: designer })
  await expect.poll(async () => (await find(title))?.agent).toBe(designer)
  await call(`/api/tasks/${design}/start`, {}, `agent:${designer}`)
  await expect.poll(async () => (await find(title))?.state).toBe('doing')
  const question = 'Which format?'
  await call(path, { title: question, kind: 'gate', subkind: 'decide', blocks: design, text: 'Pick the first format to support.',
    options: [{ id: 'csv', label: 'CSV table' }, { id: 'json', label: 'JSON document', needs_note: true }] })
  await expect.poll(async () => (await find(question))?.state).toBe('waiting')
  const gate = (await find(question))!.id
  await page.route(`**${path}`, r => rewrite(r, b => { b.items = b.items.filter((t: TaskRow) => t.id === gate || t.id === design) }))
  await page.setViewportSize({ width: 1440, height: 960 })
  await signIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${project}/i/${intent}?view=flow&task=${gate}`)
  const edge = page.locator(`.react-flow__edge[data-id="${gate}>${design}"] path.react-flow__edge-path`)
  await expect(edge).toHaveCSS('stroke-dasharray', /^5(px)?, 4(px)?$/)
  const violet = await page.evaluate(() => {
    const probe = document.body.appendChild(document.createElement('i'))
    probe.style.color = 'var(--you)'
    const color = getComputedStyle(probe).color
    probe.remove()
    return color
  })
  await expect(edge).toHaveCSS('stroke', violet)
  const panel = page.locator(`[data-task-panel="${gate}"]`), form = panel.locator('[data-gate-form]')
  await expect(form.getByRole('radiogroup', { name: 'Options' }).getByRole('radio')).toHaveCount(4)
  await form.getByText('JSON document').click()
  // The stand-in replies to a prompt ending in “reply”, confirming it read the note.
  await form.locator('textarea').fill('Keep nested data in the reply')
  await form.getByRole('button', { name: 'Answer', exact: true }).click()
  const answer = panel.locator('[data-answer="confirmed"]')
  await expect(answer).toContainText('Chose: JSON document', { timeout: 15_000 })
  await expect(answer).toContainText('Keep nested data in the reply')
  await expect(answer).toContainText(name)
  await expect(answer).toContainText('took effect')
  const whole = await d.api.get<{ task: { answers: GateAnswer[] } }>(`/api/tasks/${gate}`)
  const sent = whole.task.answers[0]!
  expect(sent.said?.agent).toBe(designer)
  expect(sent.told).toContain('option `json`')
  expect(sent.told).toContain('Keep nested data in the reply')
  expect(sent.told).not.toContain('JSON document')
})

for (const width of [1440, 420])
test(`at ${width} px a decision: an option picked with its note, taken back, sent; its words are text, and the teamlead is told its id`, async ({ page, d }) => {
  const g = await waits(d, { subkind: 'decide', options: [{ id: 'now', label: 'Now, **with** <b>this</b> build' }, { id: 'later', label: 'With the next release', needs_note: true }] })
  await page.setViewportSize({ width, height: 900 })
  await signIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${g.project}/i/${g.intent}?view=flow&task=${g.gate}`)
  const panel = page.locator(`[data-task-panel="${g.gate}"]`), form = panel.locator('[data-gate-form]')
  if (width < 1000) await page.locator('[data-width="narrow"] > nav button').nth(1).click()
  await expect(panel).toContainText('Decision')
  const options = form.getByRole('radiogroup', { name: 'Options' })
  await expect(options.locator('label')).toHaveText(['Now, **with** <b>this</b> build', /^With the next release/, /^None of these/, /^Problem/])
  await expect(options.locator('b, strong')).toHaveCount(0)
  const answer = form.getByRole('button', { name: 'Answer', exact: true })
  await expect(answer).toBeDisabled()
  await expect(answer, 'in sight while the form scrolls').toBeInViewport({ ratio: 1 })
  // By the keyboard over the whole list: a pick alone moves neither it nor the page but to the row, clear of the line with "Answer".
  const note = form.locator('textarea')
  const clear = (e: Locator) => expect.poll(async () => {
    const [it, bar] = [await e.boundingBox(), await answer.boundingBox()]
    return it!.y + it!.height <= bar!.y
  }).toBe(true)
  await options.getByRole('radio').first().focus()
  for (const row of ['With the next release', 'None of these', 'Problem']) {
    await page.keyboard.down('ArrowDown')
    await expect(options.getByRole('radio', { name: row })).toBeFocused()
    await expect(options.getByRole('radio', { name: row })).toBeChecked()
    await page.keyboard.up('ArrowDown')
    await clear(options.getByRole('radio', { name: row }))
  }
  await page.keyboard.press('ControlOrMeta+Enter')
  await expect(note).toBeFocused()
  await expect(form.getByRole('alert')).toHaveText('This answer needs a note saying what is wrong, or why it cannot be decided.')
  for (const e of [note, form.getByRole('alert')]) {
    await expect(e).toBeInViewport({ ratio: 1 })
    await clear(e)
  }
  await options.getByText('With the next release').click()
  await expect(form.getByRole('alert')).toHaveText('This answer needs a note saying why.')
  await note.fill('support is away')
  await expect(form.getByRole('alert')).toHaveCount(0)
  await answer.click()
  await panel.getByRole('button', { name: 'Undo' }).click()
  await expect(options.getByRole('radio', { name: /With the next release/ })).toBeChecked()
  await expect(form.locator('textarea')).toHaveValue('support is away')
  await answer.click()
  await expect(panel.locator('[data-answer="confirmed"]')).toContainText('Chose: With the next release', { timeout: 15_000 })
  await expect(panel.locator('[data-answer="confirmed"]')).toContainText('support is away')
  const whole = await d.api.get<{ task: { state: string; picked?: string; answers: { result: string; option?: string; text: string | null }[] } }>(`/api/tasks/${g.gate}`)
  // once: an answer recorded does not change.
  expect([whole.task.state, whole.task.picked, whole.task.answers.map(a => [a.result, a.option, a.text])]).toEqual(['answered', 'later', [['answered', 'later', 'support is away']]])
})

for (const width of [1440, 420])
test(`at ${width} px an answer that arrives beside a draft kept in an abandoned intent stands under it: nothing pressed moves`, async ({ page, d }) => {
  const g = await waits(d, { subkind: 'decide', options: [{ id: 'now', label: 'Now' }, { id: 'later', label: 'Later' }] })
  const late = (n: number) => ({ id: `0193a000-0000-7000-8000-00000000000${n}`, task: g.gate, result: 'answered', option: 'now', text: 'From another tab', at: '2026-11-21T10:00:00Z', progress: 'not_accepted', reason: 'intent_abandoned', word: 'not_accepted', files: [] })
  let abandoned = false, answers = 0
  await page.route(`**/api/tasks/${g.gate}`, r => rewrite(r, b => { b.task.answers = Array.from({ length: answers }, (_, k) => late(k + 1)) }))
  await page.route(`**/api/intents/${g.intent}`, r => rewrite(r, b => { if (abandoned) b.intent.state = 'abandoned' }))
  // A change of the intent makes the page read both again.
  const again = async () => expect((await d.api.post(`/api/intents/${g.intent}/edit`, { goal: `A goal changed, ${Math.random()}.` })).status).toBe(200)
  await page.setViewportSize({ width, height: 900 })
  await signIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${g.project}/i/${g.intent}?view=flow&task=${g.gate}`)
  const panel = page.locator(`[data-task-panel="${g.gate}"]`), form = panel.locator('[data-gate-form]')
  if (width < 1000) await page.locator('[data-width="narrow"] > nav button').nth(1).click()
  await form.getByText('Later').click()
  await form.locator('textarea').fill('Mine')
  abandoned = true
  await again()
  const discard = form.getByRole('button', { name: 'Discard' })
  await expect(discard).toBeVisible()
  // once: where it stands before anything arrives, which is compared below.
  const at = await discard.evaluate(e => e.getBoundingClientRect().top)
  for (answers of [1, 2]) {
    await again()
    await expect(panel.locator('[data-answer="not_accepted"]')).toHaveCount(answers)
    await expect.poll(() => discard.evaluate(e => e.getBoundingClientRect().top)).toBe(at)
  }
  await expect(form.locator('textarea')).toHaveValue('Mine')
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('a reply lost after the answer was written: it is recorded once, and never said not to be', async ({ page, d }) => {
  const g = await waits(d)
  let posts = 0
  // The service has it; the page gets no reply.
  await page.route('**/api/tasks/*/answer', async route => {
    posts++
    await route.fetch()
    await route.abort()
  })
  // The gate's own read comes late, so what is said meanwhile is seen.
  let read = true
  await page.route(`**/api/tasks/${g.gate}`, route => (read ? route.continue() : route.abort()))
  await page.setViewportSize({ width: 1440, height: 900 })
  await signIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${g.project}/i/${g.intent}?task=${g.gate}`)
  const panel = page.locator(`[data-task-panel="${g.gate}"]`)
  await panel.getByRole('radio', { name: 'OK' }).click()
  await panel.locator('[data-gate-form] textarea').fill('works')
  read = false
  await panel.getByRole('button', { name: 'Answer', exact: true }).click()
  await expect(panel.locator('[data-sent="unknown"]')).toContainText('No answer came back', { timeout: 15_000 })
  await expect(panel.locator('[data-gate-form]')).toHaveCount(0)
  read = true
  await expect(panel.locator('[data-answer="confirmed"]')).toContainText('works', { timeout: 15_000 })
  await expect(panel.locator('[data-answer]')).toHaveCount(1)
  // What was written stays under it, as its receipt never came: to read, copy or discard.
  await expect(panel.locator('[data-gate-form] textarea')).toHaveValue('works')
  await expect(panel.locator('[data-gate-form] textarea')).not.toBeEditable()
  await panel.getByRole('button', { name: 'Discard' }).click()
  await expect(panel.locator('[data-gate-form]')).toHaveCount(0)
  // once: the gate is answered, and nothing on the page can send another.
  expect(posts).toBe(1)
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('an answer given while the list still says the gate does not wait is sent once, its panel closed', async ({ page, d }) => {
  const g = await waits(d)
  const posts: string[] = []
  page.on('request', r => r.method() === 'POST' && r.url().endsWith('/answer') && posts.push(r.url()))
  await page.route(`**/api/intents/${g.intent}/tasks`, r => rewrite(r, b => { for (const x of b.items) if (x.id === g.gate && x.state === 'waiting') x.state = 'todo' }))
  await page.setViewportSize({ width: 1440, height: 900 })
  await signIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${g.project}/i/${g.intent}?task=${g.gate}`)
  const panel = page.locator(`[data-task-panel="${g.gate}"]`)
  await expect(page.locator(`.react-flow__node[data-id="${g.gate}"]`)).toBeVisible()
  await panel.getByRole('radio', { name: 'OK' }).click()
  await panel.locator('[data-gate-form] textarea').fill('works')
  await panel.getByRole('button', { name: 'Answer', exact: true }).click()
  await panel.locator('[data-close]').click()
  await expect.poll(async () => (await d.api.get<Whole>(`/api/tasks/${g.gate}`)).task.answers.map(a => a.text), { timeout: 15_000 }).toEqual(['works'])
  // once: the gate is answered, and nothing on the page can send another.
  expect(posts).toHaveLength(1)
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('a file dropped beside the form is not opened in the page\'s place', async ({ page, d }) => {
  await signIn(page, d)
  await expect(page.locator('.next-page')).toBeVisible()
  const kept = await page.locator('.next-page').evaluate(el => {
    const data = new DataTransfer()
    data.items.add(new File(['x'], 'x.png', { type: 'image/png' }))
    const e = new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer: data })
    el.dispatchEvent(e)
    return e.defaultPrevented
  })
  // once: what the event was left as.
  expect(kept).toBe(true)
})

test('a gate shows the design it asked about, not the one delivered while it waits, before and after the answer', async ({ page, d }) => {
  const { project, intent, line } = await idleTeamlead(d)
  await workersStopped(d, { project, id: intent })
  interface Row { id: string; title: string; state: string }
  const find = async (title: string) => (await d.api.get<{ items: Row[] }>(`/api/intents/${intent}/tasks`)).items.find(t => t.title === title)
  const call = async (path: string, body: object) => expect((await d.api.post('/api/chat/post', { place: `intent:${intent}`, to: 'teamlead', text: `call POST ${path} ${JSON.stringify(body)}` })).status).toBe(200)
  const add = async (title: string, state: string, more: object) => {
    await call(`/api/intents/${intent}/tasks`, { title, text: 'as said', line, ...more })
    await expect.poll(async () => (await find(title))?.state).toBe(state)
    return (await find(title))!.id
  }
  const design = async (title: string, note: string) => {
    const id = await add(title, 'todo', { kind: 'design' })
    await call(`/api/tasks/${id}/start`, {})
    await call(`/api/tasks/${id}/deliver`, { note, findings: [] })
    await expect.poll(async () => (await find(title))?.state).toBe('delivered')
    return id
  }
  const first = await design('Where tokens live', 'Tokens go to the keychain.')
  const { task } = await d.api.get<{ task: { output: { id: string } } }>(`/api/tasks/${first}`)
  const gate = await add('Confirm it', 'waiting', { kind: 'gate', subkind: 'decide', after: [first], inputs: [task.output.id] })
  await design('Where they live now', 'Tokens go to a file.')
  await page.setViewportSize({ width: 1440, height: 900 })
  await signIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${project}/i/${intent}?task=${gate}`)
  const panel = page.locator(`[data-task-panel="${gate}"]`)
  const asks = panel.locator('[data-given]')
  await expect(asks).toContainText('Where tokens live')
  // A link to the text it asked about, read in its window; opened or not, it can be answered.
  const read = async (shut: () => Promise<void>) => {
    await asks.getByRole('button', { name: /^d\d+ v1 Where tokens live$/ }).click()
    await expect(page.locator('[data-viewer]')).toContainText('Tokens go to the keychain.')
    await shut()
    await expect(page.locator('[data-viewer]')).toHaveCount(0)
    // Back on what opened it, however it was closed.
    await expect(asks.getByRole('button', { name: /^d\d+ v1 Where tokens live$/ })).toBeFocused()
  }
  await expect(asks).not.toContainText('Tokens go to the keychain.')
  await read(() => page.keyboard.press('Escape'))
  await read(() => pressOutside(page))
  await panel.getByRole('radio', { name: 'OK' }).click()
  await panel.getByRole('button', { name: 'Answer', exact: true }).click()
  await expect(panel.locator('[data-answer="confirmed"]')).toBeVisible({ timeout: 15_000 })
  await read(() => page.locator('[data-viewer]').getByRole('button', { name: 'Close' }).click())
  await expect(panel).not.toContainText('Where they live now')
})

// Under its input (a narrow panel) and beside it: what is pressed stays where it was.
for (const width of [420, 1440])
test(`at ${width} px an addition with a picture to the finding that caused a gate, come while it is answered, moves no control`, async ({ page, d }) => {
  const g = await waits(d)
  let added = false
  await page.route(`**/api/tasks/${g.gate}`, r => rewrite(r, b => {
    b.task.causes = ['f1']
    b.task.cause_finding = {
      id: 'f1', task: 'aaaaaaaa-0000-7000-8000-0000000000aa', no: 1, name: 'P2-1', level: 'p2', text: 'it is slow', impact: 'a wait', places: ['a.rs'], state: 'accepted', decided_note: null,
      notes: added ? [{ id: 'n1', intent: g.intent, task: null, by: 'x', text: 'slower yet', at: '2026-01-01T00:00:00Z', files: [{ id: 'a1', name: 'shot.png', mime: 'image/png', size: 9 }] }] : [],
    }
  }))
  await page.route('**/api/attachments/a1*', r => r.fulfill({ contentType: 'image/png', body: Buffer.from(PNG, 'base64') }))
  await page.setViewportSize({ width, height: 900 })
  await signIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${g.project}/i/${g.intent}?task=${g.gate}`)
  if (width < 960) await page.locator('[data-width="narrow"] > nav button').nth(1).click()
  const panel = page.locator(`[data-task-panel="${g.gate}"]`), submit = panel.getByRole('button', { name: 'Answer', exact: true })
  await panel.locator('[data-gate-form] textarea').fill('works')
  await submit.scrollIntoViewIfNeeded()
  await settled(page)
  // once: one layout, already still.
  const before = (await submit.boundingBox())!.y
  added = true
  expect((await d.api.post(`/api/intents/${g.intent}/edit`, { goal: `A goal changed at ${width}.` })).status).toBe(200)
  const note = panel.locator('[data-cause] [data-held]')
  await expect(note).toHaveCount(1)
  await settled(page)
  // once: the same layout, still.
  expect((await submit.boundingBox())!.y).toBe(before)
  if (width < 960) {
    await expect(note).toBeHidden()
    await panel.getByRole('button', { name: '1 new addition' }).click()
  }
  await expect(panel.locator('[data-cause]')).toContainText('slower yet')
  await expect(panel.locator('[data-cause]').getByRole('button', { name: 'Open shot.png' })).toBeVisible()
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test.describe('a merge gate', () => {
  // One whose teamlead has nothing to do, unlike that of the first with a line in such a repository.
  const line = (data: string) => codeLine(data, 14)
  test.use({ seeded: { profile: 'small', options: { before: data => makeRepository(data, line(data)) } } })

  /** Two gates of the line whose code is copied: the user's yes to its first commit, and its newest waiting for one. */
  async function asked(d: Daemon) {
    const c = line(d.data)
    await copied(d, c)
    const [head, first] = (await d.api.get<LineDiff>(`/api/lines/${c.line}/diff?patches=no`)).commits!.map(x => x.hash) as [string, string]
    const merge = { subkind: 'merge', line: c.line, text: 'What changes for you: an empty column is kept.' }
    const before = await waits(d, { ...merge, title: 'the first one', commit: first }, c.intent)
    expect((await d.api.post(`/api/tasks/${before.gate}/answer`, { result: 'done' })).status).toBe(200)
    return { ...c, head, first, gate: (await waits(d, { ...merge, title: 'the newest', commit: head }, c.intent)).gate }
  }

  for (const width of [1440, 420])
    test(`at ${width} px: from "needs you" by its commit, what is merged into what, a no by the keyboard with its note, and the commit in the code`, async ({ page, d, browserName }) => {
      const g = await asked(d)
      const branch = `feat/${'a'.repeat(120)}`
      await page.route(`**/api/tasks/${g.gate}`, r => rewrite(r, b => { b.task.merge.branch = branch }))
      await page.setViewportSize({ width, height: 900 })
      await signIn(page, d)
      await page.goto(`${new URL(page.url()).origin}/?right=needs`)
      const row = page.locator(`[data-row="gate"][data-id="${g.gate}"]`)
      await expect(row.locator('[data-commit]')).toHaveText(g.head.slice(0, 8))
      await row.getByRole('button').click()
      const panel = page.locator(`[data-answer-page="${g.gate}"]`), form = panel.locator('[data-gate-form]')
      const fact = (of: string) => panel.locator(`[data-fact="${of}"]`)
      await expect(fact('merge')).toHaveText(`${branch} into main (app)`)
      await expect(fact('commit').locator('[data-commit-link]')).toHaveText(g.head)
      await expect(fact('commit').locator('[data-copy] > :not(.invisible)')).toHaveText('the head of its branch, as last copied')
      await expect(fact('before')).toContainText(`You said yes to ${g.first.slice(0, 8)} in`)
      await expect(fact('before')).toContainText('Since then, 1 commit:')
      await expect(fact('before').getByRole('listitem')).toHaveText(`${g.head.slice(0, 8)} a binary changed, a page gone`)
      await expect(panel.locator('[data-of-lead]')).toContainText('an empty column is kept')
      // Neither the commit nor a long branch makes the panel wider than it is.
      for (const e of [panel, page.locator('html')]) await expect.poll(() => e.evaluate(x => x.scrollWidth - x.clientWidth)).toBe(0)

      const [yes, no] = [form.getByRole('radio', { name: /^Yes/ }), form.getByRole('radio', { name: /^No/ })]
      // Neither is picked, and "Answer" waits for one: the group reached by the keyboard picks nothing, nor does Enter in it.
      const submit = form.getByRole('button', { name: 'Answer', exact: true })
      const back = browserName === 'webkit' ? 'Alt+Shift+Tab' : 'Shift+Tab'
      // Nor does an arrow pressed in the note and still down.
      await form.locator('textarea').fill('not like this')
      await page.keyboard.down('ArrowLeft')
      await page.keyboard.press(back)
      await expect(yes).toBeFocused()
      for (const r of [yes, no]) await expect(r).not.toBeChecked()
      await expect(submit).toBeDisabled()
      await page.keyboard.up('ArrowLeft')
      await form.locator('textarea').fill('')
      await page.keyboard.press(back)
      await expect(yes).toBeFocused()
      await page.keyboard.press('Enter')
      for (const r of [yes, no]) await expect(r).not.toBeChecked()
      await expect(submit).toBeDisabled()
      // Held, as a person's is, until the choice went with the focus, which the group moves a moment after the press.
      await page.keyboard.down('ArrowDown')
      await expect(no).toBeFocused()
      await expect(no).toBeChecked()
      await page.keyboard.up('ArrowDown')
      await submit.click()
      await expect(form.getByRole('alert')).toHaveText('A no needs a note: it goes to the teamlead.')
      await form.locator('textarea').fill('not before the holidays')
      await submit.click()
      const answer = panel.locator('[data-answer="confirmed"]')
      await expect(answer).toContainText('not before the holidays', { timeout: 15_000 })
      await expect(answer).toContainText('No')
      await expect(panel).not.toContainText(/Problem|Done/)
      // once: an answer recorded does not change.
      expect((await d.api.get<Whole>(`/api/tasks/${g.gate}`)).task.answers.map(a => [a.result, a.text])).toEqual([['problem', 'not before the holidays']])

      const thread = page.locator('aside').last().locator(`[data-task-head="${g.gate}"]`)
      if (width === 1440) await page.getByRole('tab', { name: 'Conversation' }).click().then(() => thread.waitFor())
      await fact('commit').locator('[data-commit-link]').click()
      await expect(page).toHaveURL(new RegExp(`view=code.*commit=${g.head}`))
      if (width === 1440) await expect(thread, "the gate's thread stays").toBeVisible()
      await expect(page.locator('[data-commit-picker]')).toHaveValue(g.head)
      await expect.poll(() => page.locator('[data-file-row]').evaluateAll(rs => rs.map(r => r.getAttribute('data-file-row')))).toEqual(['docs/gone.md', 'img.bin'])
      await page.unrouteAll({ behavior: 'ignoreErrors' })
    })

  // The first check to come makes the list: above the answer in a narrow panel, above the next cause where there are several.
  for (const [width, causes] of [[420, 0], [420, 2], [1440, 2]] as const)
    test(`at ${width} px, with ${causes} causes: the first check of the teamlead's comes while it is answered: nothing pressed moves`, async ({ page, d }) => {
      const g = await asked(d)
      let added = false
      await page.route(`**/api/tasks/${g.gate}`, r => rewrite(r, b => {
        const cause = (n: number) => ({ id: `f${n}`, task: 'aaaaaaaa-0000-7000-8000-0000000000aa', no: n, name: `P2-${n}`, level: 'p2', text: 'it is slow', impact: 'a wait', places: ['a.rs'], state: 'accepted', decided_note: null, notes: [] })
        b.task.cause_findings = Array.from({ length: causes }, (_, k) => cause(k + 1))
        b.task.causes = b.task.cause_findings.map((f: { id: string }) => f.id)
        b.task.evidence = added ? [{ id: 'e1', task: g.gate, by: 'x', command: 'the first check', result: 'green', outcome: 'passed' }] : []
      }))
      await page.setViewportSize({ width, height: 900 })
      await signIn(page, d)
      await page.goto(`${new URL(page.url()).origin}/p/${g.project}/i/${g.intent}?view=flow&task=${g.gate}`)
      if (width < 1000) await page.locator('[data-width="narrow"] > nav button').nth(1).click()
      const panel = page.locator(`[data-task-panel="${g.gate}"]`), check = panel.locator('[data-of-lead] .check')
      await expect(panel.locator('[data-cause-of]')).toHaveCount(causes)
      await settled(page)
      const before = await places(panel)
      added = true
      expect((await d.api.post(`/api/intents/${g.intent}/edit`, { goal: `A goal changed at ${width}, ${causes}.` })).status).toBe(200)
      await expect(check).toHaveCount(1)
      await settled(page)
      // once: the same layout, still.
      expect(await moved(panel, before)).toEqual([])
      await expect(check).toBeHidden()
      await panel.getByRole('button', { name: '1 new addition' }).click()
      await expect(check).toBeVisible()
      await page.unrouteAll({ behavior: 'ignoreErrors' })
    })

  // At 320 px of the two sentences over the commits only the longer one wraps.
  for (const width of [1440, 420, 320])
    test(`at ${width} px: its code arrives, its branch goes on, its copy is no longer the line's: nothing pressed moves, and nothing is claimed that is not known`, async ({ page, d, net }) => {
      const g = await asked(d)
      const newer = 'd'.repeat(40)
      let at: 'none' | 'held' | 'newer' | 'other' = 'none'
      await page.route(`**/api/lines/${g.line}/code`, r => rewrite(r, (b: LineCode) => {
        if (at === 'none') b.copy = { state: 'none' }
        if (at === 'other' && b.copy.state === 'held') b.copy.current = false
      }))
      await page.route(`**/api/lines/${g.line}/diff?patches=no`, r => rewrite(r, (b: LineDiff) => {
        if (at !== 'newer') return
        b.to = newer
        b.commits!.unshift({ ...b.commits![0]!, hash: newer })
      }))
      await page.setViewportSize({ width, height: 900 })
      await signIn(page, d, { port: net.port })
      await page.goto(`${new URL(page.url()).origin}/p/${g.project}/i/${g.intent}?view=flow&task=${g.gate}`)
      const panel = page.locator(`[data-task-panel="${g.gate}"]`)
      if (width < 1000) await page.locator('[data-width="narrow"] > nav button').nth(1).click()
      const copy = panel.locator('[data-copy] > :not(.invisible)'), links = panel.locator('[data-commit-link]'), came = panel.locator('[data-act="redraw"]')
      const since = panel.locator('[data-since] > :not(.invisible)')
      await expect(copy).toHaveText('could not be verified in the copy')
      await expect(since).toHaveText('The commits between them cannot be shown.')
      await expect(links).toHaveCount(0)
      await settled(page)
      let before = await places(panel)
      const becomes = async (next: typeof at, says: string) => {
        at = next
        net.cut()
        await expect(page.locator('[data-connection]')).toHaveAttribute('data-connection', 'lost')
        net.restore()
        await expect(copy).toHaveText(says)
        await expect.poll(() => moved(panel, before)).toEqual([])
      }
      await becomes('held', 'the head of its branch, as last copied')
      await came.click()
      await expect(since).toHaveText('Since then, 1 commit:')
      // The gate's commit, the one agreed to before, and the one since.
      await expect(links).toHaveCount(3)
      before = await places(panel)
      await becomes('newer', `the head last copied is another: ${newer}`)
      await expect(links).toHaveCount(3)
      await becomes('other', 'could not be verified in the copy')
      await expect(since).toHaveText('The commits between them cannot be shown.')
      await expect(links).toHaveCount(0)
      await page.unrouteAll({ behavior: 'ignoreErrors' })
    })
})
