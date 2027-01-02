// The conversation (page.md 7.1, 21.7's P2b): each action this slice puts on the page, once,
// on a daemon of made-up data: W22 post, W25 take back, W32 attach, W24 what counts as read;
// threads in place of the channel; a name typed sent as its id and drawn as its chip. The
// reader moves the view by real input (the wheel), never by a set scrollTop.
import { rmSync, utimesSync, writeFileSync } from 'node:fs'
import type { Locator, Page } from '@playwright/test'
import { project, signIn, type Daemon } from './daemon'
import { asks, atFirstMeasured, expect, fixedTest, idleTeamlead, inputMethodKey, managersRestarted, placeOf, positioned, rewrite, says, settled, test } from './fixtures'

interface Message {
  author: { kind: string }
  id: string
  pos: number
  text: string
  draft: string | null
  recipient: string | null
  place: { channel: { kind: string; id: string }; root: string | null }
  delivery?: { word: string; take_back: string | null }
  attachments: { name: string }[]
}

async function open(page: Page, d: Daemon, at: string) {
  await signIn(page, d)
  await expect(page.locator('[data-level="one"]')).toBeVisible()
  await page.goto(`${new URL(page.url()).origin}${at}`)
  await expect(page.locator('[data-conversation-list]')).toBeVisible()
}

/** The newest messages of a conversation, read back as the user reads them. */
async function newest(d: Daemon, place: string, root?: string): Promise<Message[]> {
  const q = new URLSearchParams({ place, limit: '20', ...(root ? { root } : {}) })
  return (await d.api.get<{ messages: Message[] }>(`/api/chat?${q}`)).messages
}

/**
 * The boxes of message `id`'s row and of the list, read together in one step of the page; none
 * while the row is not drawn. Two reads (a count, then the row's box) let the list take the row
 * away between them (a row measured above the view, then out of the drawn range), and a box of
 * a row that is gone waits for it without end.
 */
async function boxes(list: Locator, id: string) {
  return list.evaluate((l, id) => {
    const t = l.querySelector(`[data-message="${CSS.escape(id)}"]`)
    if (!t) return undefined
    const a = t.getBoundingClientRect()
    const b = l.getBoundingClientRect()
    return { t: { y: a.top, height: a.height }, l: { y: b.top, height: b.height } }
  }, id)
}

const box = (page: Page) => page.locator('[data-box]')
/** A row of the conversation (React Flow's attribution carries a `data-message` too). */
const row = (page: Page, text: string) => page.locator('[data-conversation-list] [data-message]', { hasText: text }).last()

test('a sidecar that does not answer turns the hollow dot and words orange, a place in line stays grey', async ({ page, d }) => {
  const { id } = await project(d, 'harbor')
  await managersRestarted(d, id)
  const post = async (text: string) => {
    const r = await d.api.post('/api/chat/post', { place: `project:${id}`, text })
    expect(r.status).toBe(200)
    return r.body.message.id as string
  }
  const lost = await post('No sidecar')
  const waiting = await post('In line')
  // Give the two real messages their waiting states on both the list and its refresh.
  await page.route(u => u.pathname === '/api/chat' || u.pathname === '/api/messages', async route => {
    const response = await route.fetch()
    const body = await response.json()
    for (const m of body.messages ?? body.items) {
      if (m.id !== lost && m.id !== waiting) continue
      const beside = m.id === lost ? { kind: 'agent', state: 'lost', started: true } : { kind: 'place', place: 2 }
      m.delivery = { ...m.delivery, word: 'not_delivered', reason: null, beside, take_back: m.id === lost ? 'asked' : null }
    }
    await route.fulfill({ response, json: body })
  })
  await open(page, d, `/p/${id}`)
  const check = async (id: string, words: string, ink: string) => {
    const line = page.locator(`[data-message="${id}"] [data-state="not_delivered"]`)
    await expect(line).toContainText(words)
    await expect(async () => {
      const colours = await line.evaluate((el, ink) => {
        const probe = document.createElement('span')
        probe.style.color = `var(${ink})`
        el.append(probe)
        const expected = getComputedStyle(probe).color
        probe.remove()
        const dot = getComputedStyle(el.querySelector('.said-dot')!)
        return { expected, words: getComputedStyle(el.querySelector('span:not([aria-hidden])')!).color, border: dot.borderTopColor, fill: dot.backgroundColor }
      }, ink)
      expect(colours.fill).toBe('rgba(0, 0, 0, 0)')
      expect(colours.border).toBe(colours.expected)
      expect(colours.words).toBe(colours.expected)
    }).toPass()
  }
  await check(waiting, '2nd in line', '--ink-2')
  await check(lost, 'its sidecar does not answer', '--hold-ink')
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('a restart tells the user and keeps the instructions to the manager folded in the conversation', async ({ page, d }) => {
  const { id } = await project(d, 'harbor')
  await managersRestarted(d, id)
  const messages = () => newest(d, `project:${id}`)
  const restart = (m: Message) => m.recipient?.startsWith('agent:') && m.text.includes('You were restarted')
  await expect.poll(async () => (await messages()).some(restart)).toBe(true)
  const recent = await messages()
  const instructions = recent.find(restart)!
  const toUser = recent.filter(m => m.recipient === 'human' && m.author.kind === 'system')
  expect(toUser.length).toBeGreaterThan(0)
  const path = `/p/${id}`
  await open(page, d, path)
  const message = (m: Message) => page.locator(`[data-conversation-list] [data-message="${m.id}"]`)
  for (const m of toUser) await expect(message(m)).toBeVisible()
  // once: with the others drawn, it is not among them.
  expect(await message(instructions).count()).toBe(0)
  const toggle = page.getByRole('switch', { name: 'Shown: agent → agent, workriver → agent' })
  const label = page.locator('[data-conversation-title] label')
  await expect(label).toHaveText('Folded: agent → agent, workriver → agent')
  await expect(toggle).not.toBeChecked()
  await toggle.click()
  await expect(label).toHaveText('Shown: agent → agent, workriver → agent')
  await expect(message(instructions)).toBeVisible()
  await page.reload()
  await expect(toggle).toBeChecked()
  await expect(message(instructions)).toBeVisible()
  await toggle.click()
  await expect(message(instructions)).toHaveCount(0)
  // Its run is one line in its place; a press shows that run there, and the switch stays.
  const list = page.locator('[data-conversation-list]')
  const lines = list.locator('[data-folded]')
  await expect(lines.first()).toBeVisible()
  const runs = await lines.count() // once: at rest, how many runs there are.
  expect(runs).toBeGreaterThan(0)
  await lines.last().click()
  await expect(lines).toHaveCount(runs - 1)
  await expect(toggle).not.toBeChecked()
  await page.goto(`${d.origin}${path}#m-${instructions.id}`)
  await expect(message(instructions)).toHaveAttribute('data-at', '')
  await expect(message(instructions)).toBeInViewport()
  await expect(toggle).not.toBeChecked()
})

for (const role of ['manager', 'teamlead'])
  test(`the recipient picker offers the ${role} once as owner`, async ({ page, d }) => {
    const { project, intent } = await idleTeamlead(d)
    await open(page, d, role === 'manager' ? `/p/${project}` : `/p/${project}/i/${intent}`)
    await page.locator('[data-recipient-chip]').click()
    const picker = page.locator('[data-picker]')
    await expect(picker.locator('[data-pick=""]')).toHaveText(`to the ${role}`)
    // once: with the picker drawn, it is not in it.
    expect(await picker.locator(`[data-pick="${role}"]`).count()).toBe(0)
    if (role === 'teamlead') await expect(picker.locator('[data-pick="manager"]')).toBeVisible()
  })

for (const send of ['Meta+Enter', 'Control+Enter'])
  test(`${send} sends, once; Enter and Shift+Enter break the line`, async ({ page, d }) => {
    const b = await idleTeamlead(d)
    await open(page, d, `/p/${b.project}/i/${b.intent}`)
    const posts: string[] = []
    page.on('request', r => {
      if (new URL(r.url()).pathname === '/api/chat/post') posts.push((r.postDataJSON() as { text: string }).text)
    })
    await box(page).focus()
    await page.keyboard.type('one')
    await page.keyboard.press('Enter')
    await page.keyboard.type('two')
    await page.keyboard.press('Shift+Enter')
    await page.keyboard.type('three: reply')
    await expect(box(page)).toHaveValue('one\ntwo\nthree: reply')
    expect(posts).toEqual([])
    await page.keyboard.press(send)
    await expect(box(page)).toHaveValue('')
    await expect(row(page, 'three: reply')).not.toHaveAttribute('data-message', /^draft:/)
    expect(posts).toEqual(['one\ntwo\nthree: reply'])
  })

test('a key of the input method sends nothing, and neither moves, picks nor closes in the "#" list', async ({ page, d }) => {
  const b = await idleTeamlead(d)
  await open(page, d, `/p/${b.project}/i/${b.intent}`)
  await box(page).fill('安排')
  for (const held of [{}, { metaKey: true }, { ctrlKey: true }] as const) await inputMethodKey(box(page), 'Enter', held)
  await expect(box(page)).toHaveValue('安排')
  await box(page).fill('安排 #')
  const options = page.locator('[data-completion] [role="option"]')
  // Both of its reads are in: the intent's tasks, then the project's intents.
  await expect(options.filter({ hasText: /^i\d+#/ })).not.toHaveCount(0)
  await expect(options.filter({ hasText: /^i\d+ / })).not.toHaveCount(0)
  for (const key of ['ArrowDown', 'ArrowUp', 'Enter', 'Tab', 'Escape']) {
    await inputMethodKey(box(page), key)
    await expect(options.first()).toHaveAttribute('aria-selected', 'true')
    await expect(box(page)).toHaveValue('安排 #')
  }
  // The user's own keys still do.
  await box(page).press('ArrowDown')
  await expect(options.nth(1)).toHaveAttribute('aria-selected', 'true')
  const name = await options.nth(1).locator('.font-mono').textContent()
  await box(page).press('Enter')
  await expect(box(page)).toHaveValue(`安排 ${name} `)
})

test('W22_and_W25_a_post_shows_at_once_waits_its_turn_and_is_taken_back', async ({ page, d }) => {
  const b = await idleTeamlead(d)
  await open(page, d, `/p/${b.project}/i/${b.intent}`)
  // The fake harness holds a turn open on a message that ends in "hold" (its script).
  await box(page).fill('keep this turn open: hold')
  await box(page).press('ControlOrMeta+Enter')
  // The box is free at once, and the message is drawn from the draft before the service answers.
  await expect(box(page)).toHaveValue('')
  await expect(page.locator('[data-back]')).toBeVisible()
  const held = row(page, 'keep this turn open')
  await expect(held.locator('[data-state="in_progress"]')).toBeVisible()
  // once: the root's id, for the service.
  const root = (await held.getAttribute('data-message'))!
  await box(page).fill('first of two')
  await box(page).press('ControlOrMeta+Enter')
  await box(page).fill('second of two')
  await box(page).press('ControlOrMeta+Enter')
  const first = row(page, 'first of two')
  const second = row(page, 'second of two')
  // Each is replaced by its written row (its draft id) and waits its turn behind the held one.
  await expect(first).not.toHaveAttribute('data-message', /^draft:/)
  await expect(second).not.toHaveAttribute('data-message', /^draft:/)
  await expect(first.locator('[data-state]')).toContainText('not delivered · 1st in line')
  await expect(second.locator('[data-state]')).toContainText('not delivered · 2nd in line')
  // Sent once each, under its draft id.
  const sent = (await newest(d, `intent:${b.intent}`, root)).filter(m => m.text.endsWith('of two'))
  expect(sent.map(m => [m.text, m.draft !== null])).toEqual([
    ['first of two', true],
    ['second of two', true],
  ])
  // Take back: on the user's own waiting message; then "take-back asked" until it ends.
  await second.locator('[data-take-back="offered"]').click()
  await expect(second.locator('[data-state="taken_back"]')).toBeVisible()
  await expect(second.locator('[data-state]')).toHaveClass(/line-through/)
  await expect(first.locator('[data-take-back="offered"]')).toBeVisible()
})

test('a question the agent does not wait for is answered on its card, once, while the agent works on', async ({ page, d }) => {
  const b = await idleTeamlead(d)
  await open(page, d, `/p/${b.project}/i/${b.intent}`)
  // The fake harness asks two questions without waiting and works on; the teamlead is in its channel.
  await d.api.post('/api/chat/post', { place: `intent:${b.intent}`, text: 'see to the button: asides', draft: crypto.randomUUID() })
  const card = page.locator('[data-conversation-list] [data-card="question"]')
  // The question is the heading over its card, in a block of its own.
  const asked = page.locator('[data-conversation-list] [data-talk-block]', { has: page.locator('[data-card="question"]') })
  await expect(asked.locator('.md-first')).toHaveText('Which colour should the button be?')
  // Asked in one long word each, in the narrowest column: they break, and nothing is wider than the column.
  const inLongWords = async (shown: () => Promise<void>) => {
    const word = 'unbroken'.repeat(20)
    await page.route('**/api/chat?*', r => rewrite(r, (b: { messages: { record: { question?: { questions: { title: string; options: string[] | null }[] } } | null }[] }) => b.messages.forEach(m => m.record?.question?.questions.forEach(q => {
      q.title = word
      q.options &&= q.options.map(o => o + word)
    }))))
    await page.evaluate(() => localStorage.setItem('workriver.next.right', '340'))
    await page.reload()
    await shown()
    await expect(asked.locator('.md-first')).toHaveText(word)
    await expect(card.locator('[data-question]').nth(1)).toContainText(word)
    await expect(card.locator('[data-question]').first()).toContainText(`blue${word}`)
    await expect.poll(() => page.locator('[data-conversation-list] [data-scroller]').evaluate(e => e.scrollWidth - e.clientWidth)).toBe(0)
    await page.unrouteAll({ behavior: 'ignoreErrors' })
    await page.evaluate(() => localStorage.removeItem('workriver.next.right'))
    await page.reload()
  }
  await inLongWords(() => expect(card.getByRole('textbox').last()).toBeVisible())
  // From here on with a sign in its first question that the service takes out of what is sent.
  await page.route('**/api/chat?*', r => rewrite(r, (b: { messages: { record: { question?: { questions: { title: string }[] } } | null }[] }) => b.messages.forEach(m => m.record?.question && (m.record.question.questions[0]!.title = 'Which\u200b colour should the button be?'))))
  await page.reload()
  await expect(asked.locator('.md-first')).toHaveText('Which⟨U+200B⟩ colour should the button be?')
  const send = card.getByRole('button', { name: 'Answer', exact: true })
  await expect(send).toBeDisabled()
  await card.getByRole('radio', { name: 'blue' }).check()
  await card.getByRole('textbox').last().fill('Save')
  await send.click()
  await expect(card.locator('[data-answered]')).toContainText('answered · You · ')
  await expect(card.locator('[data-text]')).toContainText('What should it say?')
  await expect(card.locator('[data-text]')).toContainText('Save')
  // The first is the heading still, and not said again.
  await expect(card.locator('[data-text]')).not.toContainText('Which colour')
  await expect(send).toHaveCount(0)
  // The turn it asked in runs until stopped: the answer goes into it.
  await expect(card.locator('[data-state="took_effect"]')).toBeVisible()
  await expect(card.locator('[data-state]')).toHaveText('took effect')
  const id = (await page.locator('[data-conversation-list] [data-message]', { has: page.locator('[data-card="question"]') }).getAttribute('data-message'))!
  const answers = (await newest(d, `intent:${b.intent}`, id)).filter(m => m.id !== id)
  // once: the card shows the answer, so it is written: one message of the user's to that agent, in the card's thread.
  expect(answers.map(m => [m.author.kind, m.recipient, m.draft, m.text])).toEqual([['user', `agent:${b.lead}`, id, '> Which colour should the button be?\n\nblue\n\n> What should it say?\n\nSave']])
  await page.reload()
  await expect(asked.locator('.md-first')).toHaveText('Which⟨U+200B⟩ colour should the button be?')
  await expect(card.locator('[data-text]')).toContainText('blue')
  await expect(card.locator('[data-text]')).not.toContainText('Which')
  await inLongWords(async () => {
    await expect(card.locator('[data-answered]')).toBeVisible()
    await card.getByRole('button', { name: 'see the choices' }).click()
  })
})

test('an answer taken back opens its question again with what was given, and the next answer is a message of its own', async ({ page, d }) => {
  const b = await idleTeamlead(d)
  const id = await asks(d, b.intent, 'Drop the old format?')
  await open(page, d, `/p/${b.project}/i/${b.intent}`)
  const card = page.locator(`[data-conversation-list] [data-message="${id}"] [data-card="question"]`)
  const answer = card.getByRole('button', { name: 'Answer', exact: true })
  await expect(answer).toBeVisible()
  // The teamlead is in a turn that does not end: what is sent waits for it.
  await d.api.post('/api/chat/post', { place: `intent:${b.intent}`, to: 'teamlead', text: 'hold' })
  await expect.poll(async () => (await d.api.get<{ agent: { state: string } }>(`/api/agents/${b.lead}`)).agent.state).toBe('working')
  await d.api.post('/api/chat/post', { place: `intent:${b.intent}`, to: 'teamlead', text: 'quick' })
  await card.getByRole('radio', { name: 'yes' }).check()
  await answer.click()
  await card.locator('[data-take-back="offered"]').click()
  await expect(answer).toBeEnabled()
  await expect(card.getByRole('radio', { name: 'yes' })).toBeChecked()
  // Words go with a choice, and the keys send both from the field; the keyboard then stands at the answer.
  await card.getByRole('radio', { name: 'no', exact: true }).check()
  await card.getByRole('textbox', { name: 'Drop the old format? Add a note' }).fill('as I *said*')
  await page.keyboard.press('ControlOrMeta+Enter')
  await expect(card.locator('[data-answered]')).toBeVisible()
  await expect(card.locator('[data-text]')).toHaveText(['no', 'as I said'])
  await expect(card.locator('[tabindex="-1"]')).toBeFocused()
  const sent = (await newest(d, `intent:${b.intent}`, id)).filter(m => m.id !== id)
  // once: the card shows the second answer, so both are written.
  expect(sent.map(m => [m.draft, m.text])).toEqual([[id, '> Drop the old format?\n\nyes'], [`${id}:2`, '> Drop the old format?\n\nno\n\nas I *said*']])
})

test('what is written in a question\'s card is there in its thread and after, and stays when another window answers first', async ({ page, d }) => {
  const b = await idleTeamlead(d)
  await open(page, d, `/p/${b.project}/i/${b.intent}`)
  await d.api.post('/api/chat/post', { place: `intent:${b.intent}`, text: 'see to the button: asides', draft: crypto.randomUUID() })
  const asked = page.locator('[data-conversation-list] [data-message]', { has: page.locator('[data-card="question"]') })
  const card = asked.locator('[data-card="question"]')
  await card.getByRole('radio', { name: 'blue' }).check()
  await card.getByRole('textbox').last().fill('Sa')
  const id = (await asked.getAttribute('data-message'))!
  await asked.hover()
  await asked.locator('[data-reply]').click()
  await expect(page).toHaveURL(new RegExp(`thread=${id}`))
  await expect(card.getByRole('radio', { name: 'blue' })).toBeChecked()
  await expect(card.getByRole('textbox').last()).toHaveValue('Sa')
  await card.getByRole('textbox').last().fill('Save')
  await page.goBack()
  await expect(page).not.toHaveURL(/thread=/)
  await expect(card.getByRole('textbox').last()).toHaveValue('Save')
  // Another window of the user's answers, as its card does.
  const theirs = '> Which colour should the button be?\n\nred\n\n> What should it say?\n\nGo'
  // once: the service's answer; of the page it holds the message's id, which never changes.
  expect((await d.api.post('/api/chat/post', { place: `intent:${b.intent}`, root: id, to: `agent:${b.lead}`, text: theirs, draft: id })).status).toBe(200)
  await expect(card.locator('[data-text]')).toContainText('red')
  const left = card.locator('[data-left]')
  await expect(left).toContainText('blue')
  await expect(left).toContainText('Save')
  await left.getByRole('button', { name: 'discard' }).click()
  await expect(left).toHaveCount(0)
  await page.reload()
  await expect(card.locator('[data-text]')).toContainText('red')
  await expect(left).toHaveCount(0)
})

test('the_users_own_message_sent_while_the_list_puts_itself_at_its_bottom_is_drawn_there', async ({ page, d }) => {
  const b = await idleTeamlead(d)
  await signIn(page, d)
  await expect(page.locator('[data-level="one"]')).toBeVisible()
  // The channel's first read is held while the message is typed; once it is let go, the message
  // is sent as the list measures its first row, while it is putting itself at its bottom. It ends
  // in "hold": the turn it starts stays open, so nothing comes after it to move the list again.
  const sent = await atFirstMeasured(page, '[data-conversation-list]', { send: '[data-box]' })
  // Keep this channel open for the measurement by starting the next draft before confirmation.
  let post!: () => void
  const nextDraft = new Promise<void>(ok => (post = ok))
  await page.route('**/api/chat/post', async r => {
    await nextDraft
    await r.continue()
  })
  let release!: () => void
  const held = new Promise<void>(ok => (release = ok))
  let first = true
  await page.route('**/api/chat?place=*', async r => {
    const url = r.request().url()
    if (first && !url.includes('after=') && !url.includes('root=')) {
      first = false
      await held
    }
    await r.continue().catch(() => {})
  })
  await page.goto(`${new URL(page.url()).origin}/p/${b.project}/i/${b.intent}`)
  const text = 'sent while the list opens: hold'
  await box(page).fill(text)
  release()
  await sent.measured
  await box(page).fill('next topic')
  post()
  // The message as written, by its id: its row is in the list.
  let id: string | undefined
  await expect.poll(async () => (id = (await newest(d, `intent:${b.intent}`)).find(m => m.text === text)?.id)).toBeDefined()
  const at = `[data-message="${id}"]`
  await expect(page.locator(`[data-conversation-list] ${at}`)).toHaveCount(1)
  await expect(box(page)).toHaveValue('next topic')
  // Once the list has put itself in place with that row in it: the row whole in view, the view at
  // the bottom of a list longer than the view.
  await positioned(page, '[data-conversation-list]', at)
  // once: the edges at one instant, the list at rest.
  const p = await placeOf(page, '[data-conversation-list]', at)
  expect(p.overflow).toBeGreaterThan(0)
  expect(p.above).toBeGreaterThanOrEqual(-0.5)
  expect(p.below).toBeGreaterThanOrEqual(-0.5)
  expect(p.gap).toBeLessThan(1)
})

test('W32_files_go_with_their_message_and_open_without_running', async ({ page, d }) => {
  const b = await idleTeamlead(d)
  await open(page, d, `/p/${b.project}/i/${b.intent}`)
  const opened: string[] = []
  page.context().on('page', p => opened.push(p.url()))
  const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==', 'base64')
  await page.locator('[data-attach]').setInputFiles([
    { name: 'dot.png', mimeType: 'image/png', buffer: png },
    { name: 'page.html', mimeType: 'text/html', buffer: Buffer.from('<script>top.ran = true</script>') },
  ])
  await expect(page.locator('[data-attached]')).toContainText('dot.png')
  // A post always has a text: the files alone are refused, and stay.
  await box(page).press('ControlOrMeta+Enter')
  await expect(page.locator('[data-problem="noText"]')).toBeVisible()
  await box(page).fill('two files')
  await box(page).press('ControlOrMeta+Enter')
  await expect(page.locator('[data-back]')).toBeVisible()
  const r = row(page, 'two files')
  await expect(r).not.toHaveAttribute('data-message', /^draft:/)
  await expect(r.locator('[data-files] img')).toHaveAttribute('src', /^blob:/)
  // The HTML is shown as text in the viewer, never run.
  await r.locator('[data-files] button', { hasText: 'page.html' }).click()
  await expect(page.locator('[data-viewer] pre')).toHaveText('<script>top.ran = true</script>')
  // "Download" gives the bytes under the file's name.
  const download = page.waitForEvent('download')
  await page.locator('[data-viewer]').getByRole('button', { name: 'Download' }).click()
  expect((await download).suggestedFilename()).toBe('page.html')
  await expect(page.locator('[data-viewer] iframe')).toHaveCount(0)
  // once: what the script would have left for good, had it run at any time.
  expect(await page.evaluate(() => 'ran' in window)).toBe(false)
  expect(opened).toEqual([])
})

for (const became of ['changed', 'deleted'])
  test(`a file ${became} on the disk after it was attached: its message is refused by its name, with its words, and nothing is sent without it`, async ({ page, d }, info) => {
    const b = await idleTeamlead(d)
    await open(page, d, `/p/${b.project}/i/${b.intent}`)
    const path = info.outputPath('note.txt')
    writeFileSync(path, 'as it was')
    await page.locator('[data-attach]').setInputFiles(path)
    await expect(page.locator('[data-attached]')).toContainText('note.txt')
    if (became === 'deleted') rmSync(path)
    else {
      writeFileSync(path, 'as it is now, and longer')
      // A browser tells by the time of the change, in whole seconds.
      utimesSync(path, new Date(), new Date(Date.now() + 5_000))
    }
    await box(page).fill('see the file')
    await box(page).press('ControlOrMeta+Enter')
    const sent = page.locator('[data-message^="draft:"]')
    await expect(sent.locator('[data-not-sent="refused"]')).toContainText('note.txt was changed or deleted')
    await expect(sent).toContainText('see the file')
    await sent.getByRole('button', { name: 'send again' }).click()
    await expect(sent.locator('[data-not-sent="refused"]')).toBeVisible()
    // once: two posts were refused before they left the page.
    expect((await d.api.get<{ messages: { text: string }[] }>(`/api/chat?place=intent:${b.intent}`)).messages.filter(m => m.text === 'see the file')).toEqual([])
  })

test('files attached and not sent stay with the draft of their conversation, whatever is opened in between, and are in no other', async ({ page, d }) => {
  const b = await idleTeamlead(d)
  const id = await asks(d, b.intent, 'Drop the old format?')
  await open(page, d, `/p/${b.project}/i/${b.intent}`)
  const talk = page.locator('aside').last(), files = talk.locator('[data-attached] > *')
  const attach = (name: string) => talk.locator('[data-attach]').setInputFiles({ name, mimeType: 'text/plain', buffer: Buffer.from('small') })
  const warns = () => page.evaluate(() => !window.dispatchEvent(new Event('beforeunload', { cancelable: true })))
  // once: nothing is attached, and nothing asks.
  expect(await warns()).toBe(false)
  await box(page).fill('two files')
  await attach('one.txt')
  await attach('two.txt')
  await expect(files).toHaveCount(2)
  await expect.poll(warns).toBe(true)
  const stays = (way: string, away: () => Promise<unknown>, back: () => Promise<unknown>) => test.step(way, async () => {
    await away()
    await expect(files.filter({ hasText: 'one.txt' })).toHaveCount(0)
    await back()
    await expect(files).toHaveText([/^one\.txt/, /^two\.txt/])
    await expect(talk.locator('[data-box]')).toHaveValue('two files')
  })
  await stays('a thread, which has its own', async () => {
    await talk.locator(`[data-message="${id}"]`).hover()
    await talk.locator(`[data-message="${id}"] [data-reply]`).click()
    await expect(talk.locator('[data-back]')).toBeVisible()
    await attach('three.txt')
    await expect(files).toHaveText([/^three\.txt/])
  }, () => talk.locator('[data-back]').click())
  await stays('"needs you", and a page to answer, whose Talk has its own', async () => {
    await page.getByRole('tab', { name: 'Needs you' }).click()
    await page.locator(`[data-row="question"][data-id="${id}"] .irow`).click()
    await expect(page.locator('[data-talk] [data-box]')).toBeVisible()
    await expect(page.locator('[data-talk] [data-attached]')).toHaveCount(0)
  }, () => page.getByRole('tab', { name: 'Conversation' }).click())
  await stays('the column folded', () => page.keyboard.press('Control+\\'), () => page.keyboard.press('Control+\\'))
  await stays('another project', async () => {
    await page.keyboard.press('ControlOrMeta+k')
    await page.keyboard.type('lantern')
    await page.getByRole('option', { name: 'lantern', exact: true }).getByRole('button').click()
    await expect(page).not.toHaveURL(new RegExp(b.project))
  }, async () => {
    await page.goBack()
    await expect(page).toHaveURL(new RegExp(b.intent))
  })
  await files.first().getByRole('button').click()
  await expect(files).toHaveText([/^two\.txt/])
  await box(page).first().focus()
  await talk.locator('[data-send]').click()
  await expect(talk.locator('[data-back]')).toBeVisible()
  await expect(talk.locator('[data-message] [data-files]')).toContainText('two.txt')
  await talk.locator('[data-back]').click()
  await expect(files).toHaveCount(0)
})

fixedTest("the right column stays as it is while the middle goes through the intent's views and back: the same list at the same place, not read again", async ({ page, d }) => {
  const { id: harbor, intents } = await project(d, 'harbor')
  const at = (await Promise.all(intents.map(async i => ({ intent: i.id, task: (await d.api.get<{ items: { id: string; kind: string }[] }>(`/api/intents/${i.id}/tasks`)).items.find(t => t.kind === 'implement')?.id })))).find(i => i.task)!
  const task = at.task!
  const root = (await d.api.get<{ task: { thread_root: string } }>(`/api/tasks/${task}`)).task.thread_root
  const place = `intent:${at.intent}`
  const say = async (text: string, root?: string) => (await d.api.post<{ message: { id: string } }>('/api/chat/post', { place, root, text })).body.message.id
  const topic = await say('A topic of its own')
  for (const r of [root, topic, undefined]) for (let k = 1; k <= 12; k++) await say(`${k}\n\nof\n\ntwelve`, r)
  await page.setViewportSize({ width: 1440, height: 900 })
  await open(page, d, `/p/${harbor}/i/${at.intent}`)
  const reads: string[] = []
  page.on('request', r => { if (new URL(r.url()).pathname === '/api/chat') reads.push(r.url()) })
  const list = page.locator('aside').last().locator('[data-scroller]'), panel = page.locator(`[data-task-panel="${task}"]`)
  const view = (name: string) => page.getByRole('tab', { name, exact: true })
  for (const beside of ['', '&talk=channel', `&talk=channel&thread=${topic}`]) await test.step(beside || 'its own thread', async () => {
    await page.goto(new URL(`/p/${harbor}/i/${at.intent}?task=${task}${beside}`, page.url()).href)
    await expect(panel).toBeVisible()
    await settled(page)
    await list.hover()
    await page.mouse.wheel(0, -300)
    await settled(page)
    const was = await list.evaluateHandle(e => ({ e, top: e.scrollTop }))
    reads.length = 0
    const same = () => list.evaluate((e, was) => e === was.e && Math.abs(e.scrollTop - was.top) < 1 && e.scrollTop + e.clientHeight < e.scrollHeight - 1, was)
    for (const [name, go] of [['Code', () => view('Code').click()], ['Agents', () => page.keyboard.press('3')], ['Flow', () => view('Flow').click()]] as const) {
      await go()
      await expect(view(name)).toHaveAttribute('aria-selected', 'true')
      await expect(panel).toBeVisible({ visible: name === 'Flow' })
      await settled(page)
      // once: a list drawn anew would be another.
      expect(await same(), name).toBe(true)
    }
    // once: nothing was read from the press to now.
    expect(reads).toEqual([])
  })
})

test("a_picture's_URL_opens_nothing_once_it_has_loaded", async ({ page, d }) => {
  const b = await idleTeamlead(d)
  await open(page, d, `/p/${b.project}/i/${b.intent}`)
  // An agent's SVG with a script: in <img> it runs nothing; opened as a document it would.
  const svg = '<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="red"/><script>document.title="ran"</script></svg>'
  await page.locator('[data-attach]').setInputFiles([{ name: 'mark.svg', mimeType: 'image/svg+xml', buffer: Buffer.from(svg) }])
  await box(page).fill('a picture')
  await box(page).press('ControlOrMeta+Enter')
  await expect(page.locator('[data-back]')).toBeVisible()
  const img = row(page, 'a picture').locator('[data-files] img')
  await expect(img).toHaveAttribute('src', /^blob:/)
  await expect.poll(() => img.evaluate((i: HTMLImageElement) => i.complete && i.naturalWidth)).toBe(8)
  /** What a tab opened at `url` by the page shows: the document's root, or none. */
  const tab = async (url: string) => {
    const opened = page.waitForEvent('popup')
    await page.evaluate(u => void window.open(u), url)
    const p = await opened
    await p.waitForLoadState().catch(() => undefined)
    const root = await p.evaluate(() => document.documentElement?.localName ?? 'none').catch(() => 'none')
    await p.close()
    return root
  }
  // The control: a blob of the same bytes and type that is still alive opens as an SVG document.
  const alive = await page.evaluate(s => URL.createObjectURL(new Blob([s], { type: 'image/svg+xml' })), svg)
  // once: a tab of its own, opened, loaded and closed.
  expect(await tab(alive)).toBe('svg')
  // The picture's own URL was let go when it loaded: a tab at it opens nothing, and the picture stays.
  // once: as above.
  expect(await tab((await img.getAttribute('src'))!)).not.toBe('svg')
  // once: it is still there, its URL let go.
  expect(await img.evaluate((i: HTMLImageElement) => i.naturalWidth)).toBe(8)
})

test('W24_a_place_is_read_only_up_to_what_has_been_on_screen', async ({ page, d }) => {
  // The channel of the project with the most unread messages to the user.
  const harbor = await project(d, 'harbor')
  await managersRestarted(d, harbor.id)
  const unread = async () => (await d.api.get<{ items: Message[] }>(`/api/unread?place=project:${harbor.id}`)).items
  const before = await unread()
  test.skip(before.length < 2, `small has ${before.length} unread messages in harbor's channel`)
  const marks: number[] = []
  page.on('request', r => r.url().endsWith('/api/chat/read') && marks.push(JSON.parse(r.postData()!).upto))
  const newestFirst = [...before].sort((a, b) => b.pos - a.pos)
  const oldest = newestFirst.at(-1)!
  await open(page, d, `/p/${harbor.id}`)
  const list = page.locator('[data-conversation-list]')
  await expect(list).toHaveAttribute('data-end', '')
  // Opened at the newest: while the oldest unread one has not been on screen, nothing at or
  // past it is marked read.
  await page.waitForTimeout(500)
  expect(marks.every(u => u < oldest.pos)).toBe(true)
  // A turn can still be moving the list at the next sample. Visit each unread row on
  // the way up and aim for the middle of the list, turning back if we passed it.
  await list.locator('[data-scroller]').hover()
  for (const message of newestFirst) {
    await expect
      .poll(async () => {
        const b = await boxes(list, message.id)
        if (b && b.t.y >= b.l.y && b.t.y + b.t.height <= b.l.y + b.l.height) return true
        const dy = b ? Math.round(b.t.y - b.l.y + (b.t.height - b.l.height) / 2) : -300
        await page.mouse.wheel(0, Math.max(-300, Math.min(300, dy)))
        return false
      }, { intervals: [100] })
      .toBe(true)
  }
  // Every unread one has now been on screen: the place is read up to the newest of them (or
  // past it, when a newer one came to the user meanwhile and was on screen too).
  const last = newestFirst[0]!
  await expect.poll(() => Math.max(-1, ...marks)).toBeGreaterThanOrEqual(last.pos)
  await expect.poll(async () => (await unread()).length).toBe(0)
})

test.describe('a row taller than the list', () => {
  // The oldest unread message an agent wrote to the user in one of harbor's intents (drawn by
  // its text: the unread ones in harbor's own channel are all cards, drawn by their records,
  // chat/cards/), made 200 list items long: far more than four times the list's height, so
  // while only its top is inside the list no part of it crosses a quarter of the row.
  const lines = Array.from({ length: 200 }, (_, k) => `- line ${k + 1}`).join('\n')
  test.use({
    seeded: {
      profile: 'small',
      options: {
        edit: `update message set text = '${lines}' where id = (select m.id from message m where m.project_id = (select id from project where title = 'harbor') and m.intent_id is not null and m.thread_root is null and m.recipient = 'human' and m.record_kind is null and m.void_at is null and m.pos > coalesce((select r.upto from chat_read r where r.project_id = m.project_id and r.intent_id = m.intent_id and r.thread_root = ''), 0) order by m.pos limit 1);`,
      },
    },
  })

  test('W24_counts_as_read_once_its_top_edge_has_been_on_screen', async ({ page, d }) => {
    const harbor = await project(d, 'harbor')
    // The edited one, among every unread message to the user (all their pages).
    let tall: Message | undefined
    for (let after: string | undefined, first = true; first || after; first = false) {
      const p = await d.api.get<{ items: Message[]; next?: string }>(`/api/unread${after ? `?after=${after}` : ''}`)
      tall ??= p.items.find(m => m.text === lines)
      after = p.next
    }
    expect(tall, 'the edited message is unread').toBeDefined()
    const intent = tall!.place.channel.id
    const unread = async () => (await d.api.get<{ items: Message[] }>(`/api/unread?place=intent:${intent}`)).items
    await open(page, d, `/p/${harbor.id}/i/${intent}`)
    const list = page.locator('[data-conversation-list]')
    await expect(list).toHaveAttribute('data-end', '')
    // The reader turns the wheel up until the tall row's top edge is inside the list.
    await list.locator('[data-scroller]').hover()
    let b = await boxes(list, tall!.id)
    await expect
      .poll(async () => {
        b = await boxes(list, tall!.id)
        if (b && b.t.y >= b.l.y && b.t.y < b.l.y + b.l.height) return true
        await page.mouse.wheel(0, -300)
        return false
      }, { intervals: [100] })
      .toBe(true)
    // once: the two boxes that passed above.
    expect(b!.t.height).toBeGreaterThan(4 * b!.l.height)
    // The tall one has been on screen by its top: the place is read past it. (Whether a row
    // below it was ever whole on screen depends on how the wheel passed it: W24's test above.)
    await expect.poll(async () => (await unread()).some(m => m.id === tall!.id)).toBe(false)
  })
})

test('a new channel post opens its thread and Esc goes back', async ({ page, d }) => {
  const b = await idleTeamlead(d)
  await open(page, d, `/p/${b.project}/i/${b.intent}`)
  // Each message ends in "reply": the fake harness's turn says something, so its delivery takes
  // effect whenever it comes. One that did not take effect would bring the system's message where
  // it was sent (page.md 7.1): a second reply in the thread, at a time no step here waits for.
  await box(page).fill('a root for a thread: reply')
  await box(page).press('ControlOrMeta+Enter')
  await expect(page.locator('[data-back]')).toBeVisible()
  const root = row(page, 'a root for a thread')
  await expect(root).not.toHaveAttribute('data-message', /^draft:/)
  // once: the root's id, for the service.
  const id = (await root.getAttribute('data-message'))!
  // The written root opens its own thread, without a second click.
  await expect(page).toHaveURL(new RegExp(`thread=${id}`))
  await expect(page.locator('[data-back]')).toHaveText(/^← i\d+ channel$/)
  await expect(page.locator('[data-conversation-list] [data-message]').first()).toHaveAttribute('data-message', id)
  await box(page).fill('a reply in it: reply')
  await box(page).press('ControlOrMeta+Enter')
  await expect(row(page, 'a reply in it')).not.toHaveAttribute('data-message', /^draft:/)
  const replies = await newest(d, `intent:${b.intent}`, id)
  expect(replies.map(m => [m.text, m.place.root])).toEqual([
    ['a root for a thread: reply', null],
    ['a reply in it: reply', id],
  ])
  // Esc outside a field goes back to the channel, where the root counts its reply.
  await page.locator('[data-back]').focus()
  await page.keyboard.press('Escape')
  await expect(page).not.toHaveURL(/thread=/)
  await expect(row(page, 'a root for a thread').locator('[data-reply]')).toHaveText('1 reply')
  await row(page, 'a root for a thread').locator('[data-reply]').click()
  await expect(page).toHaveURL(new RegExp(`thread=${id}`))
})

test('a root says its thread has unread replies until they are read, with no reload', async ({ page, d }) => {
  // The threads of one intent with an unread reply: what the user reads below, and one read elsewhere.
  const unread = (await d.api.get<{ items: Message[] }>('/api/unread')).items.filter(m => m.place.root !== null)
  const { id: intent } = unread[0]!.place.channel
  const here = unread.filter(m => m.place.channel.id === intent)
  const [mine, elsewhere] = [...new Set(here.map(m => m.place.root!))]
  expect(elsewhere, 'two such threads').toBeDefined()
  const { id: harbor } = await project(d, 'harbor')
  await open(page, d, `/p/${harbor}/i/${intent}`)
  const reply = (root: string) => page.locator(`[data-message="${root}"] [data-reply]`)
  await expect(reply(mine!)).toHaveText(/^\d+ repl(y|ies) · unread$/)
  await expect(reply(elsewhere!)).toHaveText(/ · unread$/)
  // Read in another window: the mark goes from the channel that is on screen.
  const last = Math.max(...here.filter(m => m.place.root === elsewhere).map(m => m.pos))
  expect((await d.api.post('/api/chat/read', { place: `intent:${intent}`, root: elsewhere, upto: last })).status).toBe(200)
  await expect(reply(elsewhere!)).toHaveText(/^\d+ repl(y|ies)$/)
  await expect(reply(mine!)).toHaveText(/ · unread$/)
  // Opened and read here, then back to the channel.
  await reply(mine!).click()
  await expect(page.locator('[data-back]')).toBeVisible()
  await expect.poll(async () => (await d.api.get<{ items: Message[] }>(`/api/unread?place=intent:${intent}&root=${mine}`)).items.length).toBe(0)
  await page.locator('[data-back]').click()
  await expect(reply(mine!)).toHaveText(/^\d+ repl(y|ies)$/)
})

/** A first message sent from the channel's box, its post held: `jump` lets it go and waits for its thread. */
async function sentAndHeld(page: Page, d: Daemon) {
  const b = await idleTeamlead(d)
  await open(page, d, `/p/${b.project}/i/${b.intent}`)
  let answer!: () => void
  const held = new Promise<void>(ok => (answer = ok))
  await page.route('**/api/chat/post', async r => {
    await held
    await r.continue()
  })
  await box(page).fill('sent first: reply')
  await box(page).press('ControlOrMeta+Enter')
  await expect(box(page)).toHaveValue('')
  await expect(page.locator('[data-back]')).toHaveCount(0)
  const jump = async () => {
    answer()
    await expect(page.locator('[data-back]')).toBeVisible()
  }
  return { ...b, jump }
}

/** The list in pages of five, so that it keeps some that the view does not meet; set before the page is opened. The ids of each page read, and the reader's wheel. */
async function smallPages(page: Page) {
  const pages: string[][] = []
  await page.route(u => u.pathname === '/api/chat', async route => {
    const url = new URL(route.request().url())
    url.searchParams.set('limit', '5')
    const response = await route.fetch({ url: url.toString() })
    const body = (await response.json()) as { messages: Message[] }
    pages.push(body.messages.map(m => m.id))
    await route.fulfill({ response, json: body })
  })
  const list = page.locator('[data-conversation-list]')
  // Its row, as the page measures it: a block's margin is in it, below what the block draws.
  const above = (id: string) =>
    list.evaluate((l, id) => {
      const row = l.querySelector(`[data-message="${CSS.escape(id)}"]`)?.closest('[data-row]')
      return row != null && row.getBoundingClientRect().bottom <= l.getBoundingClientRect().top
    }, id)
  const inView = async (id: string) => {
    const b = await boxes(list, id)
    return b !== undefined && b.t.y >= b.l.y && b.t.y + b.t.height <= b.l.y + b.l.height
  }
  const wheelUntil = async (dy: number, done: () => Promise<boolean>) => {
    await list.hover()
    await expect(async () => {
      if (await done()) return
      await page.mouse.wheel(0, dy)
      expect(await done()).toBe(true)
    }).toPass({ intervals: [50] })
  }
  return { pages, above, inView, wheelUntil }
}

test('a question settled while its card is on a page beside the view: it has no form when it comes into the view', async ({ page, d }) => {
  const b = await idleTeamlead(d)
  const id = await asks(d, b.intent, 'Which name?')
  const { above, inView, wheelUntil } = await smallPages(page)
  await open(page, d, `/p/${b.project}/i/${b.intent}`)
  const card = page.locator(`[data-conversation-list] [data-message="${id}"]`)
  const answer = card.getByRole('button', { name: 'Answer', exact: true })
  await expect(answer).toBeVisible()
  // A turn that waits for the user's leave, and behind it the word to settle: when that runs no message comes, only the question changes. So long a text that the card stays out of view when the request's form goes.
  const needs = () => d.api.get<{ approvals: { approval: { id: string; options: { id: string }[] } }[]; questions: { message: string }[] }>('/api/needs')
  const before = new Set((await needs()).approvals.map(a => a.approval.id))
  await d.api.post('/api/chat/post', { place: `intent:${b.intent}`, to: 'teamlead', text: `${'a line\n\n'.repeat(60)}ask_command` })
  const request = async () => (await needs()).approvals.map(a => a.approval).find(a => !before.has(a.id))
  await expect.poll(request).toBeDefined()
  await says(d, b.intent, `/api/questions/${id}/settle`, {})
  await wheelUntil(-100, () => inView(id))
  await wheelUntil(40, () => above(id))
  await settled(page)
  const read: string[][] = []
  page.on('request', r => void (new URL(r.url()).pathname === '/api/messages' && read.push(new URL(r.url()).searchParams.get('ids')!.split(','))))
  const { id: wait, options } = (await request())!
  expect((await d.api.post(`/api/approvals/${wait}/answer`, { option: options[0]!.id })).status).toBe(200)
  await expect.poll(async () => (await needs()).questions.map(q => q.message)).not.toContain(id)
  await settled(page)
  // once: the notices have been read, each of the rows in the view, which the card is not.
  expect([read.length > 0, read.flat().includes(id)]).toEqual([true, false])
  await wheelUntil(-40, () => inView(id))
  await expect(card.locator('[data-ended="settled"]')).toHaveText('Settled by teamlead')
  await expect(answer).toHaveCount(0)
  await settled(page)
  // once: nothing more is asked; all those notices cost the card one read.
  expect(read.filter(ids => ids.includes(id))).toHaveLength(1)
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('a thread read elsewhere while its root is on a page beside the view: the root has no mark when it comes into the view', async ({ page, d }) => {
  const unread = (await d.api.get<{ items: Message[] }>('/api/unread')).items.filter(m => m.place.root !== null)
  const { root, channel: { id: intent } } = unread[0]!.place
  const upto = Math.max(...unread.filter(m => m.place.root === root).map(m => m.pos))
  const { id: harbor } = await project(d, 'harbor')
  const { pages, above, inView, wheelUntil } = await smallPages(page)
  await open(page, d, `/p/${harbor}/i/${intent}`)
  const reply = page.locator(`[data-message="${root}"] [data-reply]`)
  await wheelUntil(-200, () => inView(root!))
  await expect(reply).toHaveText(/ · unread$/)
  // Down, until the last row of its page has just left the view.
  const last = pages.find(p => p.includes(root!))!.at(-1)!
  await wheelUntil(40, () => above(last))
  // The start's own notices have been read: the next read is of the rows in the view, which the root is not.
  await settled(page)
  const again = page.waitForResponse(r => new URL(r.url()).pathname === '/api/messages')
  expect((await d.api.post('/api/chat/read', { place: `intent:${intent}`, root, upto })).status).toBe(200)
  // once: the address of the one request.
  expect(new URL((await again).url()).searchParams.get('ids')!.split(',')).not.toContain(root)
  await wheelUntil(-40, () => inView(root!))
  await expect(reply).toHaveText(/^\d+ repl(y|ies)$/)
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('what is typed on after a channel post goes into the thread that opens, and is sent there', async ({ page, d }) => {
  const b = await sentAndHeld(page, d)
  await b.jump()
  const at = new URL(page.url())
  // Typed to the page, to no box: the digits are the page's own keys outside a box (page.md 13).
  await page.keyboard.type('and 3 more, 1 2: reply')
  await expect(box(page)).toHaveValue('and 3 more, 1 2: reply')
  await expect(page).toHaveURL(at.href)
  await page.keyboard.press('ControlOrMeta+Enter')
  await expect(row(page, 'and 3 more, 1 2: reply')).not.toHaveAttribute('data-message', /^draft:/)
  const root = at.searchParams.get('thread')!
  // once: the row above is written, so the service has it.
  expect((await newest(d, `intent:${b.intent}`, root)).map(m => [m.text, m.place.root])).toEqual([
    ['sent first: reply', null],
    ['and 3 more, 1 2: reply', root],
  ])
})

test('a reader who has left the box keeps the focus where it is when the thread opens', async ({ page, d }) => {
  const b = await sentAndHeld(page, d)
  const elsewhere = page.locator('[data-conversation-title]').getByRole('switch')
  await elsewhere.focus()
  await b.jump()
  await expect(box(page)).toBeVisible()
  await expect(elsewhere).toBeFocused()
  // The reader's own way into a thread takes no focus into its box either.
  await page.locator('[data-back]').click()
  await row(page, 'sent first: reply').locator('[data-reply]').click()
  await expect(page.locator('[data-back]')).toBeVisible()
  await expect(box(page)).toBeVisible()
  await expect(box(page)).not.toBeFocused()
})

test('a tooltip kept open by the focus lies over the way back and lets a press through', async ({ page, d }) => {
  const b = await idleTeamlead(d)
  await open(page, d, `/p/${b.project}/i/${b.intent}`)
  // Higher than the room above its control, as with another font: it opens below, over the thread's head.
  await page.addStyleTag({ content: '[data-slot="tooltip-content"] { min-height: 90px }' })
  await page.locator('[data-reply]').first().click()
  const back = page.locator('[data-back]')
  await expect(back).toBeVisible()
  await page.locator('[data-conversation-title]').getByRole('switch').focus()
  const tip = page.locator('[data-slot="tooltip-content"]')
  await expect(tip).toHaveAttribute('data-side', 'bottom')
  // It covers the button's middle, where the press lands.
  await expect.poll(async () => {
    const [t, k] = [(await tip.boundingBox())!, (await back.boundingBox())!]
    const [x, y] = [k.x + k.width / 2, k.y + k.height / 2]
    return t.x < x && x < t.x + t.width && t.y < y && y < t.y + t.height
  }).toBe(true)
  await back.click()
  await expect(back).toHaveCount(0)
})

test('a_task_thread_has_its_head_and_a_name_typed_is_sent_as_its_id', async ({ page, d }) => {
  const b = await idleTeamlead(d)
  const tasks = await d.api.get<{ items: { id: string; no: number; title: string }[] }>(`/api/intents/${b.intent}/tasks`)
  test.skip(tasks.items.length === 0, 'the intent at work has no task in small')
  const task = tasks.items[0]!
  const { intent } = await d.api.get<{ intent: { no: number } }>(`/api/intents/${b.intent}`)
  const name = `i${intent.no}#${task.no}`
  await open(page, d, `/p/${b.project}/i/${b.intent}?task=${task.id}`)
  await expect(page.locator(`[data-task-head="${task.id}"]`)).toContainText(`${name} ${task.title}`)
  await page.keyboard.press('Escape')
  await expect(page.locator('[data-task-head]')).toHaveCount(0)
  // The channel is back; the task's panel stays in the middle.
  await expect(page.locator(`[data-task-panel="${task.id}"]`)).toBeVisible()
  // "#" offers the intent's tasks; the name picked is sent as the task's id and drawn as its chip.
  await box(page).fill('look at #')
  await page.locator('[data-completion] [role="option"]', { hasText: name }).first().click()
  await expect(box(page)).toHaveValue(`look at ${name} `)
  await box(page).press('End')
  // "reply" makes the harness answer, so no failure notice moves the chip before the click.
  await box(page).pressSequentially('and i99999 reply')
  const unresolved = page.locator('[data-unresolved="i99999"]')
  await expect(unresolved).toBeVisible()
  await box(page).press('ControlOrMeta+Enter')
  // Sent once its names are resolved (outbox.ts): read when it is written.
  let sent: Message | undefined
  await expect.poll(async () => (sent = (await newest(d, `intent:${b.intent}`)).find(m => m.text.startsWith('look at'))) !== undefined).toBe(true)
  expect(sent!.text).toBe(`look at <#task:${task.id}> and i99999 reply`)
  const r = page.locator(`[data-message="${sent!.id}"]`)
  await expect(r.locator('[data-chip="task"]')).toHaveText(`${name} ${task.title}`)
  await expect(unresolved).toHaveCount(0)
  await r.locator('[data-chip="task"]').click()
  await expect(page).toHaveURL(new RegExp(`task=${task.id}`))
})

test('a service of another build stops the page: what is on screen and the draft stay, nothing more is sent, one line says so, and only its reload loads the page again (wire.md 3)', async ({ page, d }) => {
  const b = await idleTeamlead(d)
  await open(page, d, `/p/${b.project}/i/${b.intent}`)
  const flow = page.locator('[data-flow]')
  await expect(flow).toBeVisible()
  await box(page).fill('a draft the stop keeps')
  const rows = page.locator('[data-conversation-list] [data-message]')
  let shown = 0
  await expect.poll(async () => (shown = await rows.count())).toBeGreaterThan(0)
  // From here the service names another build on every answer.
  const other = (u: URL) => u.pathname === '/api' || u.pathname.startsWith('/api/')
  await page.route(other, async r => {
    const response = await r.fetch()
    await r.fulfill({ response, headers: { ...response.headers(), 'x-workriver-build': 'another-build' } })
  })
  const sent: string[] = []
  page.on('request', r => {
    if (other(new URL(r.url()))) sent.push(r.url())
  })
  // Loads of the document itself; a tab's pushState is a navigation of the frame, not a load.
  let loads = 0
  page.on('load', () => {
    loads += 1
  })
  const tabs = page.getByRole('tablist').first().getByRole('tab')
  await tabs.nth(2).click()
  const line = page.locator('[data-connection="updated"]')
  await expect(line).toBeVisible()
  await expect(line).toContainText('workriver was updated: reload this page')
  // Stopped: what was shown stays, the draft too; another view's read sends nothing.
  await expect(box(page)).toHaveValue('a draft the stop keeps')
  // once: stopped, nothing of it has gone; not that it comes back.
  expect(await rows.count()).toBe(shown)
  const before = sent.length
  // Code reads on mount. Leave it again so its effect has run, even though a stopped read never settles.
  await tabs.nth(1).click()
  await expect(page.locator('[data-code], [data-no-line]')).toBeVisible()
  await tabs.nth(0).click()
  await expect(flow).toBeVisible()
  // Nothing comes later either: a retry or a reload on a timer.
  await page.waitForTimeout(1500)
  expect(sent.slice(before)).toEqual([])
  expect(loads).toBe(0)
  // The user's reload: the service is this page's build again, and the page goes on.
  await page.unroute(other)
  // The list is visible in the old document too. Check both assertions after the new one loads.
  await Promise.all([page.waitForEvent('load'), line.getByRole('button').click()])
  await expect(page.locator('[data-conversation-list]')).toBeVisible()
  await expect(line).toHaveCount(0)
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('sending clears the unknown id hint together with the box', async ({ page, d }) => {
  const b = await idleTeamlead(d)
  await open(page, d, `/p/${b.project}/i/${b.intent}`)
  const list = page.locator('[data-conversation-list]')
  await expect(list.locator('[data-scroller]')).toBeVisible()
  const bottom = () => list.evaluate(el => el.getBoundingClientRect().bottom)
  const withoutHint = await bottom()
  await box(page).fill('look at i99999')
  await expect(page.locator('[data-unresolved="i99999"]')).toBeVisible()
  await expect.poll(bottom).toBeLessThan(withoutHint)

  // Read the first change with an empty box, before a later render can clear the hint.
  const sent = await list.evaluateHandle(el => {
    const input = document.querySelector<HTMLTextAreaElement>('[data-box]')!
    const first = new Promise(resolve => {
      const observer = new MutationObserver(() => {
        if (input.value !== '') return
        observer.disconnect()
        resolve({ hint: !!document.querySelector('[data-unresolved]'), bottom: el.getBoundingClientRect().bottom })
      })
      observer.observe(el, { childList: true, subtree: true })
    })
    return { first }
  })
  await box(page).press('ControlOrMeta+Enter')
  // once: what the page recorded as the box was cleared.
  expect(await sent.evaluate(s => s.first)).toEqual({ hint: false, bottom: withoutHint })
  await expect(row(page, 'look at i99999')).toBeVisible()
})

test('the manager input stays at the foot of the column even with no messages', async ({ page, d }) => {
  const { id } = await project(d, 'harbor')
  await managersRestarted(d, id)
  await page.emulateMedia({ colorScheme: 'dark' })
  await page.route(u => u.pathname === '/api/chat', async route => {
    const response = await route.fetch()
    const { records, upto } = await response.json()
    await route.fulfill({ response, json: { records, upto, messages: [] } })
  })
  const path = `/p/${id}`
  await open(page, d, path)
  const gap = () => page.locator('[data-composer]').evaluate(el =>
    Math.round(el.closest('aside')!.getBoundingClientRect().bottom - el.getBoundingClientRect().bottom))
  for (const empty of [true, false]) {
    if (!empty) {
      await page.unrouteAll({ behavior: 'ignoreErrors' })
      await page.reload()
      await expect(page.locator('[data-conversation-list] [data-row]').first()).toBeVisible()
    } else await expect(page.locator('[data-conversation-list]')).toHaveAttribute('data-count', '0')
    for (const height of [480, 960]) {
      await page.setViewportSize({ width: 1440, height })
      await expect.poll(gap).toBe(0)
    }
  }
})

test('the input grows with wrapped text, up to eight lines, in a channel and its thread', async ({ page, d }) => {
  const { id } = await project(d, 'harbor')
  await managersRestarted(d, id)
  await open(page, d, `/p/${id}`)
  const input = box(page)
  const resize = page.getByRole('separator', { name: 'Resize the right column' })
  const scroll = page.locator('[data-conversation-list] [data-scroller]')
  const bottom = () => scroll.evaluate(e => e.scrollHeight - e.clientHeight - e.scrollTop)
  const size = () => input.evaluate(e => {
    const style = getComputedStyle(e)
    const room = e.clientHeight - parseFloat(style.paddingTop) - parseFloat(style.paddingBottom)
    return { lines: Math.round(room / parseFloat(style.lineHeight)), overflow: e.scrollHeight > e.clientHeight + 1 }
  })
  const lines = async () => (await size()).lines
  await resize.press('Home')
  await expect.poll(size).toEqual({ lines: 1, overflow: false })
  await expect.poll(() => scroll.evaluate(e => e.scrollTop)).toBeGreaterThan(0)
  await expect.poll(bottom).toBeLessThanOrEqual(1)
  // In a list that ends within a pixel its last row is never whole on the screen, nor read (chat/seen.ts).
  await expect.poll(() => scroll.evaluate(e => e.getBoundingClientRect().height % 1)).toBe(0)
  await input.fill('x')
  await expect(input).toHaveCSS('outline-style', 'none')
  await expect(input).toHaveCSS('border-top-width', '1px')
  await expect(input).toHaveCSS('padding', '6px 10px')
  await expect.poll(size).toEqual({ lines: 1, overflow: false })
  const text = 'A single line that wraps. '.repeat(4)
  await input.fill(text)
  await expect.poll(lines).toBeGreaterThan(1)
  await expect.poll(async () => (await size()).overflow).toBe(false)
  await expect.poll(bottom).toBeLessThanOrEqual(1)
  const narrow = await lines()
  await resize.press('End')
  await expect.poll(lines).toBeLessThan(narrow)
  const draft = '输入文字后自动换行。'.repeat(6)
  await input.fill(draft.slice(0, 10))
  await input.press('End')
  await page.keyboard.insertText(draft.slice(10))
  await page.reload()
  await expect(input).toHaveValue(draft)
  await expect.poll(lines).toBeGreaterThan(1)
  await input.fill('')
  await expect.poll(lines).toBe(1)
  await input.focus()
  await page.keyboard.insertText(Array.from({ length: 20 }, (_, n) => String(n)).join('\n'))
  await expect.poll(size).toEqual({ lines: 8, overflow: true })
  await expect.poll(bottom).toBeLessThanOrEqual(1)
  await input.press('ControlOrMeta+Enter')
  await expect(page.locator('[data-back]')).toBeVisible()
  await expect(input).toHaveValue('')
  await expect.poll(lines).toBe(1)
  await input.fill(draft)
  await expect(input).toHaveCSS('outline-style', 'none')
  await expect(input).toHaveCSS('padding', '6px 10px')
  await expect.poll(lines).toBeGreaterThan(1)
})

test('replacing a multiline draft keeps the conversation following new messages', async ({ page, d }) => {
  const { id } = await project(d, 'harbor')
  await managersRestarted(d, id)
  await open(page, d, `/p/${id}`)
  const input = box(page)
  const scroll = page.locator('[data-conversation-list] [data-scroller]')
  const bottom = () => scroll.evaluate(e => e.scrollHeight - e.clientHeight - e.scrollTop)
  const height = () => input.evaluate(e => e.clientHeight)
  const empty = await height()
  await input.fill('one\ntwo')
  // Start the replacement after the list has finished following the first edit.
  await settled(page)
  await expect.poll(() => scroll.evaluate(e => e.scrollTop)).toBeGreaterThan(0)
  await expect.poll(bottom).toBeLessThanOrEqual(1)
  const two = await height()
  await input.selectText()
  await page.keyboard.insertText('one\ntwo\nthree\nfour\nfive\nsix')
  await expect(input).toHaveValue('one\ntwo\nthree\nfour\nfive\nsix')
  await expect.poll(height).toBeGreaterThan(two)
  await expect.poll(bottom).toBeLessThanOrEqual(1)
  const text = 'Arrived after replacing the draft'
  const response = await d.api.post('/api/chat/post', { place: `project:${id}`, text })
  expect(response.status).toBe(200)
  await expect(row(page, text)).toBeInViewport()
  await expect.poll(bottom).toBeLessThanOrEqual(1)

  // A composition can end without an input event after beforeinput.
  await input.evaluate(el => {
    el.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }))
    el.dispatchEvent(new InputEvent('beforeinput', { bubbles: true, inputType: 'insertCompositionText', isComposing: true, data: '字' }))
    el.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true }))
  })
  await expect.poll(() => input.evaluate(e => e.style.minHeight)).toBe('')
  await input.selectText()
  await input.press('Backspace')
  await expect(input).toHaveValue('')
  await expect.poll(height).toBe(empty)
  await expect.poll(bottom).toBeLessThanOrEqual(1)
})

test('committing a composition on a wrapped line keeps the conversation following', async ({ page, d }) => {
  const { id } = await project(d, 'harbor')
  await managersRestarted(d, id)
  await open(page, d, `/p/${id}`)
  const input = box(page)
  const scroll = page.locator('[data-conversation-list] [data-scroller]')
  const bottom = () => scroll.evaluate(e => e.scrollHeight - e.clientHeight - e.scrollTop)
  // Find the first character on the second line with this browser's fonts.
  const draft = await input.evaluate((el: HTMLTextAreaElement) => {
    const one = el.clientHeight
    while (el.clientHeight === one && el.value.length < 200) el.value += '中'
    if (el.clientHeight === one) throw new Error('the draft did not wrap')
    const value = el.value
    el.value = ''
    return value
  })
  await input.fill(draft)
  await settled(page)
  await expect.poll(() => scroll.evaluate(e => e.scrollTop)).toBeGreaterThan(0)
  await expect.poll(bottom).toBeLessThanOrEqual(1)
  // WebKit commits marked text as two edits in the same turn.
  const minHeight = await input.evaluate((el: HTMLTextAreaElement) => {
    const edit = (inputType: string, data: string, from: number) => {
      const init = { bubbles: true, inputType, data }
      el.dispatchEvent(new InputEvent('beforeinput', init))
      el.setRangeText(data, from, el.value.length, 'end')
      el.dispatchEvent(new InputEvent('input', init))
    }
    edit('deleteCompositionText', '', el.value.length - 1)
    edit('insertFromComposition', '文', el.value.length)
    return el.style.minHeight
  })
  // once: the commit itself must release the height before the next frame.
  expect(minHeight).toBe('')
  await expect(input).toHaveValue(draft.slice(0, -1) + '文')
  await expect.poll(bottom).toBeLessThanOrEqual(1)
  const text = 'Arrived after committing the composition'
  const response = await d.api.post('/api/chat/post', { place: `project:${id}`, text })
  expect(response.status).toBe(200)
  await expect(row(page, text)).toBeInViewport()
  await expect.poll(bottom).toBeLessThanOrEqual(1)
})
