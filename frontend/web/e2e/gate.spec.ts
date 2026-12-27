// A gate answered in its panel (page.md 5.1a), in real browsers against the daemon of made-up
// data: from its row in "needs you", with a note and a pasted picture, taken back once and sent
// again; what the service holds then, and what is left of it on the right.
import type { Page } from '@playwright/test'
import { signIn, type Daemon } from './daemon'
import { expect, idleTeamlead, rewrite, settled, test, workersStopped } from './fixtures'

const PNG = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg=='

interface Whole {
  task: { state: string; result: string | null; thread_root: string; answers: { result: string; text: string | null; files?: { id: string; name: string; mime: string }[]; said?: { agent: string } }[] }
}

/** A gate that waits, in an intent whose teamlead does nothing by itself. */
async function waits(d: Daemon, asks: object = {}) {
  const { project, intent } = await idleTeamlead(d)
  await workersStopped(d, { project, id: intent })
  const body = JSON.stringify({ kind: 'gate', subkind: 'test', title: 'try it out', text: 'Run this:\n\n```\nnpm start\n```', ...asks })
  expect((await d.api.post('/api/chat/post', { place: `intent:${intent}`, to: 'teamlead', text: `call POST /api/intents/${intent}/tasks ${body}` })).status).toBe(200)
  const made = async () => (await d.api.get<{ items: { id: string; title: string; state: string }[] }>(`/api/intents/${intent}/tasks`)).items.find(t => t.title === 'try it out')
  await expect.poll(async () => (await made())?.state).toBe('waiting')
  return { project, intent, gate: (await made())!.id }
}

/** A picture pasted into the note, as the browser hands one over. */
const paste = (page: Page) =>
  page.locator('[data-gate-form] textarea').evaluate((area, png) => {
    const e = new Event('paste', { bubbles: true, cancelable: true })
    const file = new File([Uint8Array.from(atob(png), c => c.charCodeAt(0))], 'blank.png', { type: 'image/png' })
    Object.defineProperty(e, 'clipboardData', { value: { files: [file] } })
    area.dispatchEvent(e)
  }, PNG)

test('from "needs you" to its panel: a note and a pasted picture, taken back, sent again, recorded once', async ({ page, d }) => {
  const g = await waits(d)
  const posts: string[] = []
  page.on('request', r => r.method() === 'POST' && r.url().endsWith('/answer') && posts.push(r.url()))
  await page.setViewportSize({ width: 1440, height: 900 })
  await signIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/?right=needs`)
  const row = page.locator(`[data-row="gate"][data-id="${g.gate}"]`)
  await expect(row.getByRole('button')).toHaveCount(1)
  await row.getByRole('button').click()
  const panel = page.locator(`[data-task-panel="${g.gate}"]`)
  await expect(panel.locator('[data-io="input"] pre')).toContainText('npm start')
  await expect(page.locator(`.fnode[data-id="${g.gate}"], .react-flow__node[data-id="${g.gate}"]`).first()).toBeVisible()
  await expect(row, 'the list stays beside it').toBeVisible()

  const form = panel.locator('[data-gate-form]')
  await form.getByRole('radio', { name: 'Problem' }).click()
  await form.getByRole('button', { name: 'Submit' }).click()
  await expect(form.getByRole('alert')).toBeVisible()
  await form.locator('textarea').fill('the page is blank')
  await paste(page)
  const picture = form.getByRole('button', { name: 'Open blank.png' }).locator('img')
  await expect(picture).toBeVisible()
  await expect.poll(() => picture.evaluate(i => (i as HTMLImageElement).naturalWidth)).toBe(1)
  await form.getByRole('button', { name: 'Submit' }).click()
  await panel.getByRole('button', { name: 'Undo' }).click()
  await expect(form.locator('textarea')).toHaveValue('the page is blank')
  await expect(picture).toBeVisible()
  // Another task's place in between: what was written is kept.
  await panel.locator('[data-close]').click()
  await expect(panel).toHaveCount(0)
  await page.goBack()
  await expect(form.locator('textarea')).toHaveValue('the page is blank')
  // once: nothing was sent before the last press.
  expect(posts).toEqual([])

  await form.getByRole('button', { name: 'Submit' }).click()
  await expect(form).toHaveCount(0)
  const whole = async () => (await d.api.get<Whole>(`/api/tasks/${g.gate}`)).task
  await expect.poll(async () => (await whole()).state, { timeout: 15_000 }).toBe('answered')
  const t = await whole()
  // once: an answer recorded does not change.
  expect(t.answers.map(a => [a.result, a.text, a.files?.map(f => [f.name, f.mime])])).toEqual([['problem', 'the page is blank', [['blank.png', 'image/png']]]])
  // once: the answer is recorded, and the form that sends one is gone.
  expect(posts).toHaveLength(1)
  const answer = panel.locator('[data-answer="confirmed"]')
  await expect(answer).toContainText('the page is blank')
  await expect(answer).toContainText('To the teamlead:')
  await expect(answer.locator('[data-files] img')).toBeVisible()
  await expect(row).toContainText('no longer waits')

  // Its thread: one line each, no form and no picture there.
  await page.goto(`${new URL(page.url()).origin}/p/${g.project}/i/${g.intent}?task=${g.gate}`)
  const thread = page.locator('aside').last()
  await expect(thread.locator('[data-card="gate"] [data-head-line]')).toContainText('answered: problem')
  // The message that tells the teamlead is workriver's to an agent: hidden until asked for.
  await thread.getByRole('switch', { name: 'Messages between agents are shown' }).click()
  await expect(thread.locator('[data-card="gate_answered"] [data-head-line]')).toContainText('answered: problem')
  await expect(thread.locator('[data-files], [data-gate-form]')).toHaveCount(0)
})

for (const width of [1440, 420])
test(`at ${width} px a question: an option picked with its note, taken back, sent; its words are text, and the teamlead is told its id`, async ({ page, d }) => {
  const g = await waits(d, { subkind: 'decide', options: [{ id: 'now', label: 'Now, **with** <b>this</b> build' }, { id: 'later', label: 'With the next release', needs_note: true }] })
  await page.setViewportSize({ width, height: 900 })
  await signIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${g.project}/i/${g.intent}?view=flow&task=${g.gate}`)
  const panel = page.locator(`[data-task-panel="${g.gate}"]`), form = panel.locator('[data-gate-form]')
  if (width < 1000) await page.locator('[data-width="narrow"] > nav button').nth(1).click()
  await expect(panel).toContainText('Question')
  const options = form.getByRole('radiogroup', { name: 'Options' })
  await expect(options.locator('label')).toHaveText(['Now, **with** <b>this</b> build', /^With the next release/, /^Other/])
  await expect(options.locator('b, strong')).toHaveCount(0)
  const answer = form.getByRole('button', { name: 'Answer', exact: true })
  await expect(answer).toBeDisabled()
  await options.getByText('With the next release').click()
  await answer.click()
  await expect(form.getByRole('alert')).toBeVisible()
  await form.locator('textarea').fill('support is away')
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
  await panel.locator('[data-gate-form] textarea').fill('works')
  read = false
  await panel.getByRole('button', { name: 'Submit' }).click()
  await expect(panel.locator('[data-sent="unknown"]')).toContainText('No answer came back', { timeout: 15_000 })
  await expect(panel.locator('[data-gate-form]')).toHaveCount(0)
  read = true
  await expect(panel.locator('[data-answer="confirmed"]')).toContainText('works', { timeout: 15_000 })
  await expect(panel.locator('[data-answer]')).toHaveCount(1)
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
  await panel.locator('[data-gate-form] textarea').fill('works')
  await panel.getByRole('button', { name: 'Submit' }).click()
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

for (const width of [420, 1440])
test(`at ${width} px a gate shows the design it asked about, not what is delivered or amended while it waits, before and after the answer`, async ({ page, d }) => {
  const { project, intent } = await idleTeamlead(d)
  await workersStopped(d, { project, id: intent })
  interface Row { id: string; title: string; state: string }
  const find = async (title: string) => (await d.api.get<{ items: Row[] }>(`/api/intents/${intent}/tasks`)).items.find(t => t.title === title)
  const call = async (path: string, body: object) => expect((await d.api.post('/api/chat/post', { place: `intent:${intent}`, to: 'teamlead', text: `call POST ${path} ${JSON.stringify(body)}` })).status).toBe(200)
  const add = async (title: string, state: string, more: object) => {
    await call(`/api/intents/${intent}/tasks`, { title, text: 'as said', ...more })
    await expect.poll(async () => (await find(title))?.state).toBe(state)
    return (await find(title))!.id
  }
  const design = async (title: string, note: string, more: object = {}) => {
    const id = await add(title, 'todo', { kind: 'design', ...more })
    await call(`/api/tasks/${id}/start`, {})
    await call(`/api/tasks/${id}/deliver`, { note, findings: [] })
    await expect.poll(async () => (await find(title))?.state).toBe('delivered')
    return id
  }
  const first = await design('Where tokens live', 'Tokens go to the keychain.')
  const [asked, revised] = ['Confirm it: is the keychain where every one of the tokens is to live from now on', 'Where they live now: a file of their own, beside the settings, for every machine']
  const gate = await add(asked, 'waiting', { kind: 'gate', subkind: 'decide', after: [first] })
  await design(revised, 'Tokens go to a file.', { revises: first })
  await page.setViewportSize({ width, height: 900 })
  await signIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${project}/i/${intent}?task=${gate}`)
  if (width < 960) await page.locator('[data-width="narrow"] > nav button').nth(1).click()
  const panel = page.locator(`[data-task-panel="${gate}"]`)
  const asks = panel.locator('[data-asks]')
  await expect(asks).toContainText('Where tokens live')
  await expect(asks).toContainText('Tokens go to the keychain.')
  const submit = panel.getByRole('button', { name: 'Submit' }), mark = asks.getByText('amended since')
  await expect(mark).toBeHidden()
  await submit.scrollIntoViewIfNeeded()
  await settled(page)
  // once: one layout, already still.
  const before = await submit.boundingBox()
  await call(`/api/tasks/${first}/amend`, { note: 'Tokens go to the sky.' })
  await expect(asks.locator('[data-amended]')).toHaveText('amended since')
  await settled(page)
  // once: the same layout, still.
  expect(await submit.boundingBox()).toEqual(before)
  await expect(asks).toContainText('Tokens go to the keychain.')
  await submit.click()
  await expect(panel.locator('[data-answer="confirmed"]')).toBeVisible({ timeout: 15_000 })
  await expect(asks).toContainText('Tokens go to the keychain.')
  await expect(mark).toBeVisible()
  await expect(panel).not.toContainText(/Tokens go to (a file|the sky)/)
  // The design itself says where it was confirmed, that it was amended since, and what revised it.
  await page.goto(`${new URL(page.url()).origin}/p/${project}/i/${intent}?task=${first}`)
  if (width < 960) await page.locator('[data-width="narrow"] > nav button').nth(1).click()
  const stands = page.locator(`[data-task-panel="${first}"] [data-standing]`)
  await expect(stands).toHaveAttribute('data-standing', 'confirmed')
  // Whatever room there is, the words and the ids are whole; a title is shortened, and whole when asked for.
  for (const [lang, says] of [['en', ['Confirmed in', 'amended since ·', 'Revised in']], ['zh-CN', ['已确认：', '之后改过 ·', '已修订：']], ['ja', ['確認済み：', 'その後に修正 ·', '改訂済み：']]] as const) {
    await page.evaluate(l => localStorage.setItem('workriver.lang', l), lang)
    await page.reload()
    if (width < 960) await page.locator('[data-width="narrow"] > nav button').nth(1).click()
    for (const w of width < 960 ? [width, 320] : [width, 1410, 960]) {
      await page.setViewportSize({ width: w, height: 900 })
      await expect(stands.locator('[data-chip="task"]')).toHaveCount(2)
      for (const word of says) await expect(stands.getByText(word, { exact: true })).toBeVisible()
      await settled(page)
      // once: one layout, still.
      const cut = await stands.locator('> div').evaluateAll(ls => ls.flatMap(l => {
        const end = l.getBoundingClientRect().right + 0.5
        const words = [...l.querySelectorAll<HTMLElement>(':scope > span, .font-mono')]
        return [...words.filter(x => x.scrollWidth > x.clientWidth && x.clientWidth > 0 || x.getBoundingClientRect().right > end).map(x => x.textContent), ...(l.scrollWidth > l.clientWidth ? ['the line'] : []), ...(l.getBoundingClientRect().height === 20 ? [] : ['its height'])]
      }))
      expect(cut, `${lang} at ${w} px`).toEqual([])
      if (process.env.WORKRIVER_LOOK) await page.screenshot({ path: `${process.env.WORKRIVER_LOOK}/standing-${lang}-${w}.png` })
    }
  }
  await stands.locator('[data-chip="task"]').first().focus()
  await expect(page.getByRole('tooltip')).toContainText(asked)
})

test('the lines of the flow: dots into work under way, dashes from a secondary input, both still; the legend lies over nothing until it is asked for', async ({ page, d }) => {
  const { project, intent } = await idleTeamlead(d)
  await workersStopped(d, { project, id: intent })
  const find = async (title: string) => (await d.api.get<{ items: { id: string; title: string; state: string }[] }>(`/api/intents/${intent}/tasks`)).items.find(t => t.title === title)
  const call = async (path: string, body: object) => expect((await d.api.post('/api/chat/post', { place: `intent:${intent}`, to: 'teamlead', text: `call POST ${path} ${JSON.stringify(body)}` })).status).toBe(200)
  const add = async (title: string, after: string[]) => {
    await call(`/api/intents/${intent}/tasks`, { title, text: 'as said', kind: 'research', after })
    await expect.poll(async () => (await find(title))?.state).toBe('todo')
    return (await find(title))!.id
  }
  const [one, two] = [await add('Compare stores', []), await add('Compare prices', [])]
  const both = await add('Weigh them', [two, one])
  await call(`/api/tasks/${both}/start`, {})
  await expect.poll(async () => (await find('Weigh them'))?.state).toBe('doing')
  await signIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${project}/i/${intent}?task=${both}`)
  const drawn = (from: string) => page.locator(`.react-flow__edge[data-id="${from}>${both}"] path.react-flow__edge-path`)
  await expect(drawn(two)).toHaveCSS('stroke-dasharray', /^2(px)?, 6(px)?$/)
  await expect(drawn(one)).toHaveCSS('stroke-dasharray', /^4(px)?, 4(px)?$/)
  for (const from of [one, two]) await expect(drawn(from)).toHaveCSS('animation-name', 'none')
  // Outside the graph, closed at first and after a reload; Esc closes it and not the panel, and so does a press elsewhere.
  const legend = page.getByRole('button', { name: 'Legend' }), lines = page.locator('.edge-key')
  await expect(legend).toBeVisible()
  await expect(page.locator('.react-flow').getByRole('button', { name: 'Legend' })).toHaveCount(0)
  await expect(lines).toHaveCount(0)
  await legend.click()
  await expect(lines).toHaveText(['Flowed', 'Flowing now', 'Secondary input'])
  if (process.env.WORKRIVER_LOOK) await page.screenshot({ path: `${process.env.WORKRIVER_LOOK}/lines.png` })
  await page.keyboard.press('Escape')
  await expect(lines).toHaveCount(0)
  await expect(page.locator(`[data-task-panel="${both}"]`)).toBeVisible()
  await legend.click()
  await expect(lines).toHaveCount(3)
  await page.locator(`[data-task-panel="${both}"]`).click({ position: { x: 5, y: 5 } })
  await expect(lines).toHaveCount(0)
  await legend.click()
  await expect(lines).toHaveCount(3)
  await page.reload()
  await expect(legend).toBeVisible()
  await expect(lines).toHaveCount(0)
})

// The note is longer than a read of the gate gives: what is past its beginning has its own read.
for (const width of [420, 1440])
test(`at ${width} px a gate about a long delivery is confirmed only once all of it is shown: reading, failed, tried again, with nothing pressed moving`, async ({ page, d }) => {
  const { project, intent } = await idleTeamlead(d)
  await workersStopped(d, { project, id: intent })
  interface Row { id: string; title: string; state: string }
  const find = async (title: string) => (await d.api.get<{ items: Row[] }>(`/api/intents/${intent}/tasks`)).items.find(t => t.title === title)
  const call = async (path: string, body: object) => expect((await d.api.post('/api/chat/post', { place: `intent:${intent}`, to: 'teamlead', text: `call POST ${path} ${JSON.stringify(body)}` })).status).toBe(200)
  const add = async (title: string, state: string, more: object) => {
    await call(`/api/intents/${intent}/tasks`, { title, text: 'as said', ...more })
    await expect.poll(async () => (await find(title))?.state).toBe(state)
    return (await find(title))!.id
  }
  const long = (last: string) => [...Array.from({ length: 24 }, (_, k) => `Point ${k + 1} of it.${' And why it is so, at length.'.repeat(20)}`), last].join('\n\n')
  const design = await add('Where tokens live', 'todo', { kind: 'design' })
  await call(`/api/tasks/${design}/start`, {})
  await call(`/api/tasks/${design}/deliver`, { note: long('But only on a Mac.'), findings: [] })
  await expect.poll(async () => (await find('Where tokens live'))?.state).toBe('delivered')
  const gate = await add('Confirm it', 'waiting', { kind: 'gate', subkind: 'decide', after: [design] })
  const { task } = await d.api.get<{ task: { asks: { delivery: string }[] } }>(`/api/tasks/${gate}`)
  const pinned = task.asks[0]!.delivery
  // Amended since: what is read is still the message the gate asks about.
  await call(`/api/tasks/${design}/amend`, { note: long('Everywhere now.') })
  await page.setViewportSize({ width, height: 900 })
  await signIn(page, d)
  // Held, then failed; held again, then let through.
  let end!: () => void, held!: Promise<void>, how: 'fail' | 'go' = 'fail'
  const hold = () => { held = new Promise<void>(ok => { end = ok }) }
  hold()
  await page.route(url => url.pathname === `/api/messages/${pinned}`, async route => {
    await held
    return how === 'fail' ? route.abort() : route.continue()
  })
  await page.goto(`${new URL(page.url()).origin}/p/${project}/i/${intent}?task=${gate}`)
  if (width < 960) await page.locator('[data-width="narrow"] > nav button').nth(1).click()
  const panel = page.locator(`[data-task-panel="${gate}"]`)
  const place = panel.locator('[data-asked-whole]'), submit = panel.getByRole('button', { name: 'Submit' }), given = panel.locator('[data-answer]')
  await expect(place).toHaveAttribute('data-asked-whole', 'reading')
  await expect(place).toContainText('Reading the whole text…')
  await expect(place).toContainText('Point 1 of it.')
  await expect(submit).toBeDisabled()
  // Where it is while the read is held, and that it is there when the read has ended.
  const stays = async (ended: () => Promise<void>) => {
    await submit.scrollIntoViewIfNeeded()
    await settled(page)
    // once: one layout, already still.
    const before = await submit.boundingBox()
    end()
    await ended()
    await settled(page)
    // once: the same layout, still.
    expect(await submit.boundingBox()).toEqual(before)
  }
  const again = place.getByRole('button', { name: 'Try again' })
  await stays(() => expect(again).toBeVisible())
  await expect(submit).toBeDisabled()
  // A problem needs no whole text to be said.
  await panel.getByRole('radio', { name: 'Problem' }).click()
  await expect(submit).toBeEnabled()
  await panel.getByRole('radio', { name: 'Done' }).click()
  await expect(submit).toBeDisabled()
  await expect(given).toHaveCount(0)
  how = 'go'
  hold()
  await again.click()
  await expect(submit).toBeDisabled()
  await stays(() => expect(place).toHaveAttribute('data-asked-whole', 'here'))
  await expect(place).toContainText('But only on a Mac.')
  await expect(place).not.toContainText('Everywhere now.')
  await expect(submit).toBeEnabled()
  await submit.click()
  await expect(panel.locator('[data-answer="confirmed"]')).toBeVisible({ timeout: 15_000 })
  await page.unrouteAll({ behavior: 'ignoreErrors' })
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
  const panel = page.locator(`[data-task-panel="${g.gate}"]`), submit = panel.getByRole('button', { name: 'Submit' })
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
