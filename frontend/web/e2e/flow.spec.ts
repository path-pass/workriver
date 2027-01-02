// An intent's flow (page.md 5.1, 21.7's P3): a node sets the task's address and an address
// (a chip's) picks its node; a change redraws only what it changed; the line key folds and is
// remembered.
import { watchDeliveredNode } from '../perf/flowChecks'
import type { Locator, Page } from '@playwright/test'
import { codeLine, commitMore, copied, makeRepository } from './code'
import { project, signIn, type Daemon } from './daemon'
import { expect, idleTeamlead, pressOutside, rewrite, settled, test, workersStopped } from './fixtures'

interface Task {
  id: string
  no: number
  line: string | null
  state: string
  agent: string | null
  after: string[]
}

/** Harbor's delegated intent with the most tasks and the list of those tasks. */
async function busiest(d: Daemon) {
  const p = await project(d, 'harbor')
  let best: { id: string; no: number; tasks: Task[] } | undefined
  for (const i of p.intents.filter(i => i.state === 'delegated')) {
    const tasks = (await d.api.get<{ items: Task[] }>(`/api/intents/${i.id}/tasks`)).items
    if (!best || tasks.length > best.tasks.length) best = { id: i.id, no: i.no, tasks }
  }
  return { project: p.id, intents: p.intents, ...best! }
}

const node = (page: Page, id: string) => page.locator(`.fnode[data-task="${id}"]`)

/** Opens an intent's flow, signed in, and waits for its graph. */
async function openFlow(page: Page, d: Daemon, projectId: string, intent: string, query = '') {
  await signIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${projectId}/i/${intent}?view=flow${query}`)
  await expect(page.locator('[data-graph]')).toBeVisible()
}

/**
 * From now on, which nodes the page draws again (a node's subtree changed in the DOM, by its
 * task) and where each node is (its transform), read back by `changes`.
 */
async function watchNodes(page: Page) {
  await page.evaluate(() => {
    const w = window as unknown as { touched: Set<string> }
    w.touched = new Set()
    const root = document.querySelector('.flow-graph .react-flow__nodes')!
    new MutationObserver(ms => {
      for (const m of ms) {
        const el = (m.target instanceof Element ? m.target : m.target.parentElement)?.closest('.react-flow__node')
        w.touched.add(el?.getAttribute('data-id') ?? '(the list)')
      }
    }).observe(root, { subtree: true, childList: true, attributes: true, characterData: true })
  })
  const places = () => page.evaluate(() => Object.fromEntries([...document.querySelectorAll('.react-flow__node')].map(n => [n.getAttribute('data-id'), (n as HTMLElement).style.transform])))
  const before = await places()
  return {
    before,
    places,
    touched: () => page.evaluate(() => [...(window as unknown as { touched: Set<string> }).touched].sort()),
  }
}

test('a_node_sets_the_tasks_address_and_a_chip_picks_its_node', async ({ page, d }) => {
  const i = await busiest(d)
  expect(i.tasks.length, 'an intent with tasks').toBeGreaterThan(2)
  await page.setViewportSize({ width: 1100, height: 560 })
  await openFlow(page, d, i.project, i.id)
  const [first, last] = [i.tasks[0]!, i.tasks[i.tasks.length - 1]!]
  // Its name is the page's drawing of its id: the intent's number and the task's.
  await expect(node(page, first.id)).toHaveAttribute('data-name', `i${i.no}#${first.no}`)
  await node(page, first.id).click()
  await expect(page).toHaveURL(new RegExp(`[?&]task=${first.id}`))
  await expect(node(page, first.id)).toHaveAttribute('aria-pressed', 'true')
  // A chip leads to its task's address (go(), as every link of the page does): its node is
  // picked and scrolled into view, the one before no longer picked.
  await page.evaluate(task => {
    const u = new URL(window.location.href)
    u.searchParams.set('task', task)
    window.history.pushState(null, '', u)
    window.dispatchEvent(new Event('workriver:address'))
  }, last.id)
  await expect(node(page, last.id)).toHaveAttribute('aria-pressed', 'true')
  await expect(node(page, last.id)).toBeInViewport()
  await expect(page.locator('.fnode[aria-pressed="true"]'), 'one node picked').toHaveCount(1)
  // The keyboard picks too.
  const other = page.locator('.fnode[aria-pressed="false"]').first()
  const otherId = (await other.getAttribute('data-task'))!
  await other.focus()
  await page.keyboard.press('Enter')
  await expect(page).toHaveURL(new RegExp(`[?&]task=${otherId}`))
  await expect(node(page, otherId)).toHaveAttribute('aria-pressed', 'true')
  // An address opened as it is picks its node and shows it.
  await page.goto(`${new URL(page.url()).origin}/p/${i.project}/i/${i.id}?view=flow&task=${last.id}`)
  await expect(node(page, last.id)).toHaveAttribute('aria-pressed', 'true')
  await expect(node(page, last.id)).toBeInViewport()
})

/** An agent no list has: it is named by the task's own read. */
const AGENT = 'aaaaaaaa-0000-7000-8000-0000000000aa'
const panel = (page: Page, id: string) => page.locator(`[data-task-panel="${id}"]`)

test('a click on a node opens the panel and the thread, with the node still in view; Esc closes the thread, then the panel, then the picked line', async ({ page, d }) => {
  const i = await busiest(d)
  const work = i.tasks.filter(t => (t as Task & { kind: string }).kind === 'implement')
  const last = work[work.length - 1]!
  await page.setViewportSize({ width: 1440, height: 900 })
  await openFlow(page, d, i.project, i.id, `&task=${last.id}`)
  await expect(panel(page, last.id)).toBeVisible()
  await page.locator('[data-close]').click()
  await expect(page.locator('[data-task-panel]')).toHaveCount(0)
  await expect(page).not.toHaveURL(/task=/)
  await page.locator('[data-line-key] [data-line] button').first().click()
  await expect(page.locator('.fnode[data-mark]').first()).toBeVisible()
  await node(page, last.id).click()
  await expect(panel(page, last.id).locator('[data-io="input"]')).toBeVisible()
  await expect(panel(page, last.id).locator('[data-io="output"]')).toBeVisible()
  await expect(page.locator(`[data-task-head="${last.id}"]`)).toBeVisible()
  await expect(node(page, last.id)).toBeInViewport({ ratio: 1 })
  // One thing a press.
  await page.keyboard.press('Escape')
  await expect(page.locator('[data-task-head]')).toHaveCount(0)
  await expect(panel(page, last.id)).toBeVisible()
  await expect(page).toHaveURL(new RegExp(`task=${last.id}.*talk=channel`))
  await page.keyboard.press('Escape')
  await expect(page.locator('[data-task-panel]')).toHaveCount(0)
  await expect(page.locator('.fnode[data-mark]').first()).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(page.locator('.fnode[data-mark]')).toHaveCount(0)
})

test("the panel's height is what the reader made it, on another task and after a reload; the graph under it is the same one", async ({ page, d }) => {
  const i = await busiest(d)
  await page.setViewportSize({ width: 1440, height: 900 })
  await openFlow(page, d, i.project, i.id)
  await page.locator('[data-graph]').evaluate(e => ((e as HTMLElement).dataset.same = ''))
  await page.locator('.fnode').first().click()
  const under = page.locator('[data-task-place]')
  const bar = under.getByRole('separator')
  const height = async () => Math.round((await under.boundingBox())!.height)
  const first = await height()
  const at = (await bar.boundingBox())!
  await page.mouse.move(at.x + at.width / 2, at.y + at.height / 2)
  await page.mouse.down()
  await page.mouse.move(at.x + at.width / 2, at.y + at.height / 2 + 80, { steps: 4 })
  await page.mouse.up()
  await expect.poll(height).toBeLessThan(first - 60)
  const made = await height()
  await expect(page.locator('[data-graph][data-same]'), 'the graph is not made anew').toHaveCount(1)
  await page.goto(`${new URL(page.url()).origin}/p/${i.project}/i/${i.id}?task=${i.tasks[0]!.id}`)
  await expect(panel(page, i.tasks[0]!.id)).toBeVisible()
  await expect.poll(height).toBe(made)
})

test('one column at a time, the panel is in the place of the graph, and "flow" goes back to it', async ({ page, d }) => {
  const i = await busiest(d)
  await page.setViewportSize({ width: 700, height: 900 })
  await signIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${i.project}/i/${i.id}?task=${i.tasks[0]!.id}`)
  await page.locator('[data-width="narrow"] > nav button').nth(1).click()
  await expect(panel(page, i.tasks[0]!.id)).toBeVisible()
  await expect(page.locator('[data-graph]')).toHaveCount(0)
  await page.locator('[data-close]').click()
  await expect(page.locator('[data-graph]')).toBeVisible()
  await expect(page.locator('[data-task-panel]')).toHaveCount(0)
})

/** A delivered implement task of Harbor's busiest intent, with its thread's root. */
async function delivered(d: Daemon) {
  const i = await busiest(d)
  const t = i.tasks.find(t => t.state === 'delivered' && (t as Task & { kind: string }).kind === 'implement')!
  const { task } = await d.api.get<{ task: { thread_root: string } }>(`/api/tasks/${t.id}`)
  return { ...i, task: t.id, root: task.thread_root }
}
const tab = (page: Page, n: number) => page.getByRole('tablist').filter({ hasText: 'Needs you' }).getByRole('tab').nth(n)

/** The delivery is told to the teamlead: folded until the switch shows what is between agents. */
const between = (page: Page) => page.getByRole('switch', { name: 'Shown: agent → agent, workriver → agent' })

for (const width of [1440, 900])
  test(`a task's thread folds what is between agents, a press shows a run where it is, the switch all of it, at ${width} px`, async ({ page, d }) => {
    const i = await delivered(d)
    await page.setViewportSize({ width, height: 900 })
    await signIn(page, d)
    await page.goto(`${new URL(page.url()).origin}/p/${i.project}/i/${i.id}?task=${i.task}`)
    if (width < 960) await page.locator('[data-width="narrow"] > nav button').nth(2).click()
    const list = page.locator('[data-conversation-list]')
    const card = list.locator('[data-card="delivered"]')
    const runs = list.locator('[data-folded]')
    await expect(runs.first()).toBeVisible()
    await expect(card).toHaveCount(0)
    // Its head says what its root says.
    await expect(list.locator(`[data-message="${i.root}"]`)).toHaveCount(0)
    await expect(async () => {
      if ((await card.count()) === 0) await runs.last().click()
      await expect(card.first()).toBeVisible({ timeout: 500 })
    }).toPass()
    await expect(between(page)).not.toBeChecked()
    await between(page).click()
    await expect(runs).toHaveCount(0)
    await expect(card.first()).toBeVisible()
    await between(page).click()
    // What was opened by hand stays so.
    await expect(card.first()).toBeVisible()
  })

test('one column at a time, "see the result" and a task\'s chip in the conversation show the work', async ({ page, d }) => {
  const i = await delivered(d)
  await page.setViewportSize({ width: 700, height: 900 })
  await signIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${i.project}/i/${i.id}?thread=${i.root}`)
  await between(page).click()
  await page.getByRole('button', { name: 'see the result' }).first().click()
  await expect(panel(page, i.task)).toBeVisible()
  await page.locator('[data-width="narrow"] > nav button').nth(2).click()
  await expect(panel(page, i.task)).toHaveCount(0)
  await page.goto(`${new URL(page.url()).origin}/p/${i.project}/i/${i.id}?task=${i.task}`)
  await page.locator(`[data-task-head="${i.task}"] [data-chip="task"]`).click()
  await expect(panel(page, i.task)).toBeVisible()
})

test('"see the result" in the task\'s own thread opens the panel and leaves the thread and its box as they are', async ({ page, d }) => {
  const i = await delivered(d)
  await page.setViewportSize({ width: 1440, height: 900 })
  await signIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${i.project}/i/${i.id}?thread=${i.root}`)
  await between(page).click()
  const link = page.getByRole('button', { name: 'see the result' }).first()
  await expect(link).toBeVisible()
  const box = page.locator('aside textarea').last()
  await box.fill('half a sentence')
  await settled(page)
  await box.evaluate(e => ((e as HTMLElement).dataset.same = ''))
  const chats: string[] = []
  page.on('request', r => new URL(r.url()).pathname === '/api/chat' && chats.push(r.url()))
  await link.click()
  await expect(panel(page, i.task).locator('[data-io="output"]')).toBeVisible()
  await settled(page)
  await expect(page.locator('textarea[data-same]')).toHaveValue('half a sentence')
  // once: what the page asked since the press.
  expect(chats.filter(u => u.includes(i.root)), 'the thread is not read again').toEqual([])
})

test('"needs you" and back keep the thread that was there, by the tabs, by the keys and by the browser\'s back; closing the panel leaves the channel', async ({ page, d }) => {
  const i = await delivered(d)
  const other = (await d.api.get<{ items: { id: string }[] }>(`/api/intents/${i.id}/tasks`)).items.find(t => t.id !== i.task)!
  const { task } = await d.api.get<{ task: { thread_root: string } }>(`/api/tasks/${other.id}`)
  const R = task.thread_root
  await page.setViewportSize({ width: 1440, height: 900 })
  await openFlow(page, d, i.project, i.id, `&task=${i.task}`)
  await expect(page.locator(`[data-task-head="${i.task}"]`)).toBeVisible()
  await page.locator('[data-back]').click()
  await expect(page.locator('[data-back]')).toHaveCount(0)
  const channel = page.url()
  await page.goto(`${channel}&thread=${R}`)
  const inR = async () => {
    await expect(page.locator('[data-back]')).toBeVisible()
    // The thread's own task, not the one the middle has picked.
    await expect(page.locator('[data-task-head]')).toHaveAttribute('data-task-head', other.id)
    await expect(page).toHaveURL(new RegExp(`thread=${R}`))
    await expect(panel(page, i.task)).toBeVisible()
  }
  const inNeeds = () => expect(tab(page, 1)).toHaveAttribute('aria-selected', 'true')
  await inR()
  await tab(page, 1).click()
  await inNeeds()
  await tab(page, 0).click()
  await inR()
  await page.goBack()
  await inNeeds()
  await page.goBack()
  await inR()
  await page.goForward()
  await inNeeds()
  await page.goForward()
  await inR()
  await page.locator('[data-panel-head]').click()
  await page.keyboard.press('g')
  await page.keyboard.press('n')
  await inNeeds()
  await page.keyboard.press('g')
  await page.keyboard.press('c')
  await inR()
  await page.locator('[data-close]').click()
  await expect(page).toHaveURL(new RegExp(`/i/${i.id}\\?view=flow$`))
  await expect(page.locator('[data-back]')).toHaveCount(0)
})

test('"g" then "n" goes to "needs you" when the page is drawn again between the two keys', async ({ page, d }) => {
  const i = await busiest(d)
  await page.setViewportSize({ width: 1440, height: 900 })
  await openFlow(page, d, i.project, i.id)
  await page.keyboard.press('g')
  await page.setViewportSize({ width: 1100, height: 900 })
  await expect(page.locator('[data-width="medium"]')).toBeVisible()
  await page.keyboard.press('n')
  await expect(tab(page, 1)).toHaveAttribute('aria-selected', 'true')
})

for (const [named, name] of [['one unbroken word', 'w'.repeat(48)], ['many words', 'worker '.repeat(40).trim()]] as const)
test(`at its least height and 440 px wide a panel with a long title, many dependencies and a long agent's name (${named}) keeps its controls, its request and its texts in reach`, async ({ page, d }) => {
  const i = await busiest(d)
  const t = i.tasks.find(t => t.state === 'doing') ?? i.tasks[0]!
  await page.route(`**/api/tasks/${t.id}`, r => rewrite(r, b => {
    b.task.state = 'doing'
    b.task.agent = AGENT
    b.names = { ...b.names, [AGENT]: { kind: 'agent', name } }
    b.task.title = 'a very long title '.repeat(30)
    b.task.after = i.tasks.filter(x => x.id !== t.id).map(x => x.id)
  }))
  await page.addInitScript(() => {
    localStorage.setItem('workriver.next.task-panel', '236')
    localStorage.setItem('workriver.next.right', '640')
  })
  // The left column a strip of 44 px, the right one 640 px.
  await page.setViewportSize({ width: 1124, height: 640 })
  await openFlow(page, d, i.project, i.id, `&task=${t.id}`)
  const p = panel(page, t.id)
  await expect(p.locator('[data-io="input"]')).toBeVisible()
  await expect.poll(async () => Math.round((await page.locator('[data-task-place]').boundingBox())!.height)).toBe(236)
  // once: one layout, already still.
  const inside = await p.evaluate(e => {
    const f = e.getBoundingClientRect()
    const of = (s: string) => e.querySelector(s)!.getBoundingClientRect()
    const body = (e.querySelector('[role="group"]') as HTMLElement).getBoundingClientRect(), facts = e.querySelector('[data-facts]')!
    return { waits: of('[data-waits]').bottom <= f.bottom && of('[data-waits]').height > 0, body: Math.round(Math.min(body.bottom, f.bottom) - body.top), clipped: facts.scrollHeight > facts.clientHeight, facts: facts.clientHeight }
  })
  const frame = (await p.boundingBox())!
  for (const control of [p.locator('[data-close]'), p.getByRole('button', { name: 'Copy link' })]) {
    const at = (await control.boundingBox())!
    // once: the panel is drawn and nothing changes it.
    expect(at.x + at.width, 'a control is in the frame').toBeLessThanOrEqual(frame.x + frame.width)
    // once: the same.
    expect(at.y + at.height, 'and in its first row').toBeLessThan(frame.y + 48)
  }
  await p.locator('[data-who-what]').focus()
  await expect(page.getByRole('tooltip').first(), 'the whole name, by the keyboard too').toContainText(name)
  expect(inside.waits, 'the line of the request is in the panel').toBe(true)
  expect(inside.body, 'the texts keep their room').toBeGreaterThanOrEqual(90)
  expect(inside.clipped, 'the facts are cut').toBe(true)
  expect(inside.facts, 'and can be scrolled to').toBeGreaterThan(15)
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

/** The buttons of the panel that a user cannot come to: scrolled to, one is whole in the panel and nothing lies over it. */
const outOfReach = (p: Locator) => p.evaluate(async e => {
  const out: string[] = []
  for (const b of e.querySelectorAll<HTMLElement>('button')) {
    if (b.closest('[data-io]')) continue
    b.scrollIntoView({ block: 'nearest' })
    await new Promise(r => requestAnimationFrame(r))
    const f = e.getBoundingClientRect(), at = b.getBoundingClientRect()
    const top = document.elementFromPoint(at.x + at.width / 2, at.y + at.height / 2)
    if (at.top < f.top - 0.5 || at.bottom > f.bottom + 0.5 || !(top && b.contains(top))) out.push(b.textContent || b.getAttribute('aria-label') || '?')
  }
  return out
})

for (const [what, height] of [['its least height', 640], ['a window lower than that', 420]] as const)
test(`at ${what} every button of a panel is in reach and its facts are there: both forms open with files and a long refusal, and a long drop`, async ({ page, d }) => {
  const i = await busiest(d)
  const t = i.tasks.find(t => t.state === 'doing') ?? i.tasks[0]!
  const long = 'why it is so, at length. '.repeat(120)
  let dropped = false
  await page.route(`**/api/tasks/${t.id}`, r => rewrite(r, b => {
    b.task.state = dropped ? 'dropped' : 'doing'
    b.task.title = 'a very long title '.repeat(30)
    if (dropped) b.task.dropped = { by: 'user', at: '2026-11-20T12:00:00Z', why: long }
  }))
  await page.route(`**/api/tasks/${t.id}/notes`, r => r.fulfill({ status: 422, json: { refused: { code: 'work.odd', params: {}, message: long } } }))
  await page.addInitScript(() => localStorage.setItem('workriver.next.task-panel', '236'))
  await page.setViewportSize({ width: 1124, height })
  await openFlow(page, d, i.project, i.id, `&task=${t.id}`)
  const p = panel(page, t.id), foot = p.locator('[data-foot]')
  const facts = () => p.locator('[data-facts]').evaluate(e => e.clientHeight)
  await foot.getByRole('button', { name: 'Add to what it asks' }).click()
  await foot.getByRole('textbox').fill('As CSV')
  await foot.locator('input[type="file"]').setInputFiles([1, 2, 3, 4, 5, 6].map(n => ({ name: `a-long-name-of-a-file-${n}.log`, mimeType: 'text/plain', buffer: Buffer.from('x') })))
  await foot.getByRole('button', { name: 'Add', exact: true }).click()
  await expect(foot.getByRole('alert')).toBeVisible()
  await foot.getByRole('button', { name: 'No longer needed' }).click()
  await foot.getByRole('textbox', { name: 'Why it is no longer needed' }).fill(long)
  await expect(foot.getByRole('button', { name: 'Mark no longer needed' })).toBeEnabled()
  await expect.poll(() => outOfReach(p)).toEqual([])
  await expect.poll(facts).toBeGreaterThan(15)
  dropped = true
  await page.reload()
  await expect(p.locator('[data-dropped]')).toContainText('why it is so')
  await expect.poll(() => outOfReach(p)).toEqual([])
  await expect.poll(facts).toBeGreaterThan(15)
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

for (const state of ['delivered', 'dropped'] as const)
test(`a task ${state} elsewhere takes nothing from who is writing to it: the field with its focus, words and file, where it was`, async ({ page, d }) => {
  const i = await busiest(d)
  const t = i.tasks.find(t => t.state === 'doing') ?? i.tasks[0]!
  let now = 'doing'
  await page.route(`**/api/tasks/${t.id}`, r => rewrite(r, b => {
    b.task.state = now
    if (now === 'dropped') b.task.dropped = { by: 'user', at: '2026-11-20T12:00:00Z', why: 'superseded' }
  }))
  await page.setViewportSize({ width: 1440, height: 900 })
  await openFlow(page, d, i.project, i.id, `&task=${t.id}`)
  const foot = panel(page, t.id).locator('[data-foot]')
  await foot.getByRole('button', { name: 'Add to what it asks' }).click()
  const field = foot.getByRole('textbox')
  await field.fill('As CSV')
  await foot.locator('input[type="file"]').setInputFiles({ name: 'run.log', mimeType: 'text/plain', buffer: Buffer.from('x') })
  await expect(foot.locator('[data-file]')).toBeVisible()
  await field.focus()
  const at = await field.boundingBox()
  now = state
  expect((await d.api.post(`/api/intents/${i.id}/edit`, { goal: `A goal changed, ${Math.random()}.` })).status).toBe(200)
  await expect(foot.locator('[data-late]')).toBeVisible()
  await expect(field).toBeFocused()
  await expect(field).toHaveValue('As CSV')
  await expect(foot.locator('[data-file]')).toBeVisible()
  await expect.poll(() => field.boundingBox()).toEqual(at)
  await expect(foot.getByRole('button', { name: 'Add', exact: true })).toHaveCount(0)
  await foot.getByRole('button', { name: 'Discard' }).click()
  await expect(field).toHaveCount(0)
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

// The row of the reason, wide and wrapping, alone and under an addition: every way the task ends or its team does.
for (const width of [1440, 420]) for (const both of [false, true]) for (const end of ['delivered', 'dropped', 'team stopped'] as const)
test(`${end} elsewhere at ${width} px${both ? ', an addition open too' : ''}: the reason being written stays where it is, with its focus`, async ({ page, d }) => {
  const i = await busiest(d)
  const t = i.tasks.find(t => t.state === 'doing') ?? i.tasks[0]!
  let over = false
  await page.route(`**/api/tasks/${t.id}`, r => rewrite(r, b => {
    b.task.state = over && end !== 'team stopped' ? end : 'doing'
    if (b.task.state === 'dropped') b.task.dropped = { by: 'user', at: '2026-11-20T12:00:00Z', why: 'superseded' }
  }))
  await page.route(`**/api/intents/${i.id}`, r => rewrite(r, b => { if (over && end === 'team stopped') b.team.state = 'stopped' }))
  await page.setViewportSize({ width, height: 900 })
  await signIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${i.project}/i/${i.id}?view=flow&task=${t.id}`)
  if (width < 960) await page.locator('[data-width="narrow"] > nav button').nth(1).click()
  const foot = panel(page, t.id).locator('[data-foot]')
  if (both) {
    await foot.getByRole('button', { name: 'Add to what it asks' }).click()
    await foot.getByRole('textbox').fill('As CSV')
    await foot.locator('input[type="file"]').setInputFiles({ name: 'run.log', mimeType: 'text/plain', buffer: Buffer.from('x') })
    await expect(foot.locator('[data-file]')).toBeVisible()
  }
  await foot.getByRole('button', { name: 'No longer needed' }).click()
  const reason = foot.getByRole('textbox', { name: 'Why it is no longer needed' })
  await reason.fill('nobody asks for it')
  await expect(reason).toBeFocused()
  const at = await reason.boundingBox()
  over = true
  expect((await d.api.post(`/api/intents/${i.id}/edit`, { goal: `A goal changed, ${Math.random()}.` })).status).toBe(200)
  await expect(reason).toHaveAttribute('readonly', '')
  await expect(reason).toBeFocused()
  await expect(reason).toHaveValue('nobody asks for it')
  await expect(foot.locator('[data-drop] [role="status"]').last()).toBeVisible()
  await expect.poll(() => reason.boundingBox()).toEqual(at)
  // What is over is gone at once, not faded under what comes in its room.
  await expect(foot.locator('.invisible button').first()).toHaveCSS('transition-property', 'none')
  await expect(foot.getByRole('button', { name: 'Mark no longer needed' })).toHaveCount(0)
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('an answer and a drop in their seconds, their panels closed, are not sent once the intent is seen abandoned; the words are there', async ({ page, d }) => {
  const i = await busiest(d)
  const [t, g] = i.tasks.filter(t => (t as Task & { kind: string }).kind !== 'review') as [Task, Task]
  let abandoned = false
  await page.route(`**/api/tasks/${t.id}`, r => rewrite(r, b => { b.task.state = 'doing' }))
  await page.route(`**/api/tasks/${g.id}`, r => rewrite(r, b => { Object.assign(b.task, { kind: 'gate', subkind: 'test', state: 'waiting', answers: [] }) }))
  await page.route(`**/api/intents/${i.id}/tasks`, r => rewrite(r, b => { for (const x of b.items) if (x.id === t.id) x.state = 'doing'; else if (x.id === g.id) Object.assign(x, { kind: 'gate', subkind: 'test', state: 'waiting' }) }))
  await page.route(`**/api/intents/${i.id}`, r => rewrite(r, b => { if (abandoned) b.intent.state = 'abandoned' }))
  const posts: string[] = []
  page.on('request', r => { if (r.method() === 'POST' && /\/(drop|answer)$/.test(r.url())) posts.push(r.url()) })
  await page.setViewportSize({ width: 1440, height: 900 })
  await page.clock.install()
  await openFlow(page, d, i.project, i.id, `&task=${g.id}`)
  // The page's time stands still but for what is run here: less than an answer's three seconds
  // until the end is seen, however slow the machine is. All of it, this jump, the steps (2.5 s at
  // most) and the 10 s at the end, stays under `SILENT_MS` (stream.ts): a byte that comes before
  // the jump starts that count, and at its end the page would take its connection for lost.
  await page.clock.pauseAt(Date.now() + 10_000)
  await panel(page, g.id).getByRole('textbox').fill('Saw it')
  await panel(page, g.id).getByRole('radio', { name: 'OK' }).click()
  await panel(page, g.id).getByRole('button', { name: 'Answer', exact: true }).click()
  await node(page, t.id).click()
  await panel(page, t.id).getByRole('button', { name: 'No longer needed' }).click()
  await panel(page, t.id).getByRole('textbox').fill('nobody asks for it')
  await panel(page, t.id).getByRole('button', { name: 'Mark no longer needed' }).click()
  await panel(page, t.id).locator('[data-close]').click()
  await expect(page.locator('[data-task-panel]')).toHaveCount(0)
  abandoned = true
  expect((await d.api.post(`/api/intents/${i.id}/edit`, { goal: `A goal changed, ${Math.random()}.` })).status).toBe(200)
  // A view reads at most every 200 ms of its time: one such step after the notice is enough.
  let run = 0
  await expect.poll(async () => {
    if (run < 2500) await page.clock.runFor(250)
    run += 250
    return page.locator('[data-goal]').textContent()
  }, { intervals: [250, 1000] }).toContain('A goal changed')
  await page.clock.runFor(10_000)
  await node(page, g.id).click()
  await expect(panel(page, g.id).locator('[data-late="intent"]')).toBeVisible()
  await expect(panel(page, g.id).getByRole('textbox')).toHaveValue('Saw it')
  await node(page, t.id).click()
  await expect(panel(page, t.id).getByRole('textbox')).toHaveValue('nobody asks for it')
  // once: what the page sent, after its seconds were over.
  expect(posts).toEqual([])
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

for (const [width, height] of [[420, 640], [1100, 480]] as const)
test(`under a long goal at ${width} by ${height} px the column scrolls: the panel has its room, and its output, its foot and the way back are in reach`, async ({ page, d }) => {
  const i = await busiest(d)
  const t = i.tasks.find(t => t.state === 'doing') ?? i.tasks[0]!
  await page.route(`**/api/tasks/${t.id}`, r => rewrite(r, b => { b.task.state = 'doing' }))
  await page.route(`**/api/intents/${i.id}`, r => rewrite(r, b => { b.intent.goal = 'A goal said at length. '.repeat(200) }))
  await page.setViewportSize({ width, height })
  await signIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${i.project}/i/${i.id}?view=flow&task=${t.id}`)
  if (width < 960) await page.locator('[data-width="narrow"] > nav button').nth(1).click()
  await page.locator('[data-goal] button').click()
  await expect(page.locator('[data-goal] button')).toHaveAttribute('aria-expanded', 'true')
  const p = panel(page, t.id)
  await expect.poll(() => p.evaluate(e => e.clientHeight)).toBeGreaterThan(200)
  await p.locator('[data-close]').scrollIntoViewIfNeeded()
  // Seen by the user, not only laid out: within the window, with nothing over it.
  const seen = (b: Locator) => b.evaluate(e => {
    e.scrollIntoView({ block: 'nearest' })
    const r = e.getBoundingClientRect(), top = document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2)
    return r.top >= 0 && r.bottom <= innerHeight && top !== null && e.contains(top)
  })
  for (const b of [p.locator('[data-close]'), p.locator('[data-io="input"] h3'), p.locator('[data-io="output"] h3'), p.getByRole('button', { name: 'Add to what it asks' }), p.getByRole('button', { name: 'No longer needed' })])
    await expect.poll(() => seen(b)).toBe(true)
  await p.locator('[data-close]').click()
  await expect(p).toHaveCount(0)
  await expect(page.locator('[data-graph]')).toBeVisible()
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

/** A delivered review of the busiest intent with a finding decided with a note, and that finding. */
async function reviewed(d: Daemon) {
  const i = await busiest(d)
  for (const t of i.tasks.filter(t => (t as Task & { kind: string }).kind === 'review' && t.state === 'delivered')) {
    const { task } = await d.api.get<{ task: { thread_root: string; findings: { id: string; name: string; text: string; decided_note: string | null }[] } }>(`/api/tasks/${t.id}`)
    const f = task.findings.at(-1)
    if (f?.decided_note) return { ...i, task: t.id, root: task.thread_root, f, count: task.findings.length }
  }
  throw new Error('the busiest intent has no review with a decided finding')
}

interface Filed {
  delivery_files?: { id: string }[]
  evidence?: { files?: { id: string }[] }[]
}

/** A task of the made-up data whose delivery and one of whose checks have files. */
async function filed(d: Daemon) {
  const p = await project(d, 'harbor')
  for (const i of p.intents.filter(i => i.state === 'delegated')) {
    for (const t of (await d.api.get<{ items: Task[] }>(`/api/intents/${i.id}/tasks`)).items.filter(t => t.state === 'delivered')) {
      const { task } = await d.api.get<{ task: Filed }>(`/api/tasks/${t.id}`)
      const of = task.evidence?.find(e => e.files)?.files
      if (task.delivery_files && of) return { project: p.id, id: i.id, task: t.id, note: task.delivery_files.map(f => f.id), check: of.map(f => f.id) }
    }
  }
  throw new Error('no delivery with files in the made-up data')
}

test("a delivery's files are under its note and a check's on its row; none of them is in the conversation", async ({ page, d }) => {
  const i = await filed(d)
  await page.setViewportSize({ width: 1440, height: 900 })
  await openFlow(page, d, i.project, i.id, `&task=${i.task}`)
  const out = panel(page, i.task).locator('[data-io="output"]')
  // Of one record the chips come before the pictures, as under a message.
  const ids = async (l: Locator) => (await l.evaluateAll(all => all.map(x => x.getAttribute('data-file')))).sort()
  await expect(out.locator('.check [data-file]')).toHaveCount(i.check.length)
  await expect.poll(() => ids(out.locator('.check [data-file]'))).toEqual([...i.check].sort())
  await expect.poll(() => ids(out.locator('[data-file]'))).toEqual([...i.note, ...i.check].sort())
  const picture = out.locator('.check img')
  await expect(picture).toHaveAttribute('src', /^blob:/)
  await expect.poll(() => picture.evaluate((x: HTMLImageElement) => x.naturalWidth)).toBeGreaterThan(0)
  for (const id of [...i.note, ...i.check]) await expect(page.locator(`[data-message] [data-file="${id}"]`)).toHaveCount(0)
  await picture.scrollIntoViewIfNeeded()
  await test.info().attach('files', { body: await page.screenshot(), contentType: 'image/png' })
})

test("a review's node opens its findings in the middle; its thread's cards are one line each and lead to them", async ({ page, d }) => {
  const i = await reviewed(d)
  await page.setViewportSize({ width: 1440, height: 900 })
  await openFlow(page, d, i.project, i.id)
  await node(page, i.task).click()
  const row = panel(page, i.task).locator(`[data-finding="${i.f.id}"]`)
  await expect(panel(page, i.task).locator('[data-finding]')).toHaveCount(i.count)
  await expect(row.getByText(i.f.decided_note!)).toHaveCount(0)
  const thread = page.locator('aside').last()
  const card = thread.locator('[data-card="finding"]', { hasText: i.f.name })
  await expect(card).toHaveText(new RegExp(`^${i.f.name}· \\w+see the finding`))
  await expect(thread.locator('[data-card="delivered"] [data-text]')).toHaveCount(0)
  await expect(thread.locator(`[data-task-head="${i.task}"] [data-head]`)).toHaveCount(0)
  await settled(page)
  const chats: string[] = []
  page.on('request', r => new URL(r.url()).pathname === '/api/chat' && chats.push(r.url()))
  await card.getByRole('button', { name: 'see the finding' }).click()
  await expect(row).toHaveAttribute('data-picked')
  await expect(row.getByText(i.f.decided_note!)).toBeVisible()
  await settled(page)
  // once: what the page asked since the press.
  expect(chats.filter(u => u.includes(i.root)), 'the thread is not read again').toEqual([])
  // Pressed again it is folded and no longer named; the browser's back leaves the review.
  await row.getByRole('button', { name: i.f.name, exact: true }).click()
  await expect(row).not.toHaveAttribute('data-picked')
  await expect(page).not.toHaveURL(/finding=/)
})

// The output wide (one row each), and narrow (what came of it under the text), beside its input and under it.
for (const width of [1800, 1440, 1124])
test(`at ${width} px a finding's text and what came of it are in the row, unfolded or not, and unfolding moves neither`, async ({ page, d }) => {
  const i = await reviewed(d)
  await page.addInitScript(() => localStorage.setItem('workriver.next.right', '640'))
  await page.setViewportSize({ width, height: 900 })
  await openFlow(page, d, i.project, i.id, `&task=${i.task}`)
  const row = panel(page, i.task).locator(`[data-finding="${i.f.id}"]`)
  await expect(row).toBeVisible()
  await settled(page)
  const places = () => row.evaluate(e => {
    const f = e.getBoundingClientRect(), of = (s: string) => e.querySelector(s)!.getBoundingClientRect()
    const text = of('[data-problem]'), became = of('[data-became]')
    return { text: [Math.round(text.left - f.left), Math.round(text.top - f.top)], left: Math.round(became.left - f.left), inside: text.width > 40 && became.right <= f.right + 1 && became.width > 40 }
  })
  const folded = await places()
  // once: one layout, already still.
  expect(folded.inside).toBe(true)
  await row.getByRole('button', { name: `Details of ${i.f.name}` }).click()
  await expect(row.getByText(i.f.decided_note!)).toBeVisible()
  // once: the same, unfolded.
  expect(await places()).toEqual(folded)
})

// The same widths: a decision that gets its first tasks, seen live, under an unfolded long finding.
for (const width of [1800, 1440, 1124])
test(`at ${width} px the tasks a finding leads to come without moving the next finding`, async ({ page, d }) => {
  const i = await reviewed(d)
  const caused = i.tasks.filter(t => t.id !== i.task).slice(0, 2)
  let led = false
  await page.route(`**/api/tasks/${i.task}`, r => rewrite(r, b => {
    const f = b.task.findings.at(-1)
    const long = { ...f, level: 'p2', text: 'the token is still taken after it has run out '.repeat(12), state: 'accepted', leads_to: led ? caused.map(t => t.id) : [] }
    b.task.findings = [{ ...long, id: 'first', no: 1, name: 'P2-1' }, { ...long, id: 'next', no: 2, name: 'P2-2', leads_to: [] }]
  }))
  await page.addInitScript(() => localStorage.setItem('workriver.next.right', '640'))
  await page.setViewportSize({ width, height: 900 })
  await openFlow(page, d, i.project, i.id, `&task=${i.task}&finding=first`)
  const first = panel(page, i.task).locator('[data-finding="first"]'), next = panel(page, i.task).locator('[data-finding="next"]')
  await expect(first).toHaveAttribute('data-state', 'open')
  await settled(page)
  const y = async () => Math.round((await next.boundingBox())!.y - (await first.boundingBox())!.y)
  const before = await y()
  led = true
  expect((await d.api.post(`/api/intents/${i.id}/edit`, { goal: `A goal changed at ${width}.` })).status).toBe(200)
  await expect(first.locator('[data-became] .chip')).toHaveCount(2)
  await settled(page)
  // once: one layout, already still.
  expect(await y()).toBe(before)
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('a finding named already is led to again: unfolded, in view, with no entry in the history', async ({ page, d }) => {
  const i = await reviewed(d)
  await page.setViewportSize({ width: 1440, height: 900 })
  await openFlow(page, d, i.project, i.id, `&task=${i.task}`)
  const row = panel(page, i.task).locator(`[data-finding="${i.f.id}"]`)
  const see = page.locator('aside').last().locator('[data-card="finding"]', { hasText: i.f.name }).getByRole('button', { name: 'see the finding' })
  await expect(see).toBeVisible()
  const entries = await page.evaluate(() => history.length)
  await see.click()
  await expect(row.getByText(i.f.decided_note!)).toBeVisible()
  await row.getByRole('button', { name: `Details of ${i.f.name}` }).click()
  await expect(row.getByText(i.f.decided_note!)).toHaveCount(0)
  await see.click()
  await expect(row.getByText(i.f.decided_note!)).toBeVisible()
  await expect(row).toBeInViewport()
  // once: every press is over.
  expect(await page.evaluate(() => history.length)).toBe(entries)
})

test("a review's delivery card, wide, is one line: its link in the row of its counts and its commit", async ({ page, d }) => {
  const i = await reviewed(d)
  await page.addInitScript(() => localStorage.setItem('workriver.next.right', '640'))
  await page.setViewportSize({ width: 1800, height: 900 })
  await openFlow(page, d, i.project, i.id, `&task=${i.task}`)
  const card = page.locator('aside').last().locator('[data-card="delivered"]')
  await between(page).click()
  await expect(card.getByRole('button', { name: 'see the result' })).toBeVisible()
  await settled(page)
  const box = async (l: Locator) => (await l.boundingBox())!
  const row = await box(card.locator('[data-head-line]')), link = await box(card.getByRole('button', { name: 'see the result' }))
  // once: one layout, already still.
  expect([row.height < 1.6 * link.height, link.y >= row.y - 1 && link.y + link.height <= row.y + row.height + 1], 'one line, the link in it').toEqual([true, true])
})

test("with the intent's tasks not read, a narrow page's review says so and reads them again", async ({ page, d }) => {
  const i = await reviewed(d)
  const caused = i.tasks.filter(t => t.id !== i.task).slice(0, 2)
  let fail = true
  await page.route(`**/api/intents/${i.id}/tasks`, r => (fail ? r.fulfill({ status: 500, json: {} }) : r.continue()))
  await page.route(`**/api/tasks/${i.task}`, r => rewrite(r, b => { Object.assign(b.task.findings.at(-1), { state: 'accepted', leads_to: caused.map(t => t.id) }) }))
  await signIn(page, d)
  await page.setViewportSize({ width: 900, height: 900 })
  await page.goto(`${new URL(page.url()).origin}/p/${i.project}/i/${i.id}?view=flow&task=${i.task}`)
  await page.getByRole('navigation', { name: 'Places' }).getByRole('button', { name: 'Work' }).click()
  const p = panel(page, i.task), chips = p.locator(`[data-finding="${i.f.id}"] [data-became] .chip`)
  await expect(chips).toHaveText(caused.map(t => t.id.slice(0, 8)))
  fail = false
  await page.locator('[data-task-place] [data-failed]').getByRole('button', { name: 'try again' }).click()
  await expect(chips.first()).toContainText(`#${caused[0]!.no}`)
  await expect(page.locator('[data-task-place] [data-failed]')).toHaveCount(0)
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test("with the intent's tasks not read, a narrow page's commit says so and reads them again", async ({ page, d }) => {
  const c = codeLine(d.data)
  let fail = true
  await page.route(`**/api/intents/${c.intent}/tasks`, r => (fail ? r.fulfill({ status: 500, json: {} }) : r.continue()))
  await signIn(page, d)
  await page.setViewportSize({ width: 900, height: 900 })
  await page.goto(`${new URL(page.url()).origin}/p/${c.project}/i/${c.intent}?view=flow&commit=${'a'.repeat(40)}`)
  await page.getByRole('navigation', { name: 'Places' }).getByRole('button', { name: 'Work' }).click()
  const at = page.locator('[data-loose]')
  const again = at.locator('[data-failed]').getByRole('button', { name: 'try again' })
  await expect(again).toBeVisible()
  await expect(at.locator('[data-placeholder]')).toHaveCount(0)
  fail = false
  await again.click()
  await expect(at.locator('[data-failed]')).toHaveCount(0)
  // No line has that commit, or no code has arrived: either way it was read.
  await expect(at.locator('[data-not-here]').or(at.getByText('No code has arrived yet.'))).toBeVisible()
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('the line of the finding that caused a task opens its review with that finding unfolded', async ({ page, d }) => {
  const i = await reviewed(d)
  const t = i.tasks.find(t => (t as Task & { kind: string }).kind === 'implement')!
  // Its cause is this finding, whatever the sample has.
  const { task: review } = await d.api.get<{ task: { findings: { id: string }[] } }>(`/api/tasks/${i.task}`)
  await page.route(`**/api/tasks/${t.id}`, r => rewrite(r, b => {
    b.task.causes = [i.f.id]
    b.task.cause_finding = review.findings.find(f => f.id === i.f.id)
  }))
  await page.setViewportSize({ width: 1440, height: 900 })
  await openFlow(page, d, i.project, i.id, `&task=${t.id}`)
  await panel(page, t.id).locator('[data-cause] button').first().click()
  const row = panel(page, i.task).locator(`[data-finding="${i.f.id}"]`)
  await expect(row).toHaveAttribute('data-picked')
  await expect(row.getByText(i.f.decided_note!)).toBeVisible()
  await expect(page).toHaveURL(new RegExp(`task=${i.task}&finding=${i.f.id}`))
  await expect(page.locator(`[data-task-head="${i.task}"]`)).toBeVisible()
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

/** A finding of the made-up data that was added to, with its review. */
async function addedTo(d: Daemon) {
  const p = await project(d, 'harbor')
  for (const i of p.intents.filter(i => i.state === 'delegated')) {
    for (const t of (await d.api.get<{ items: Task[] }>(`/api/intents/${i.id}/tasks`)).items.filter(t => t.state === 'delivered')) {
      const { task } = await d.api.get<{ task: { findings: { id: string; impact: string; places: string[]; notes?: { text: string; files?: { id: string }[] }[] }[] } }>(`/api/tasks/${t.id}`)
      const f = task.findings.find(f => f.notes)
      if (f) return { project: p.id, id: i.id, task: t.id, f, notes: f.notes! }
    }
  }
  throw new Error('no finding of the made-up data was added to')
}

test('a finding says what is left, where, and what was added to it, with its picture', async ({ page, d }) => {
  const i = await addedTo(d)
  await page.setViewportSize({ width: 1440, height: 900 })
  await openFlow(page, d, i.project, i.id, `&task=${i.task}`)
  const row = panel(page, i.task).locator(`[data-finding="${i.f.id}"]`)
  await expect(row.locator('[data-added]')).toContainText(String(i.notes.length))
  await row.locator('.fchev').click()
  await expect(row).toContainText(i.f.impact)
  await expect(row).toContainText(i.f.places[0]!)
  await expect(row.locator('li')).toHaveCount(i.notes.length)
  for (const [k, n] of i.notes.entries()) await expect(row.locator('li').nth(k)).toContainText(n.text)
  const picture = row.locator('li img')
  await expect(picture).toHaveCount(1)
  await expect.poll(() => picture.evaluate((x: HTMLImageElement) => x.naturalWidth)).toBeGreaterThan(0)
})

// An addition with its picture and a decision of the teamlead come while the user is about to press.
test('what comes to an unfolded finding moves neither its buttons nor its Undo', async ({ page, d }) => {
  const i = await addedTo(d)
  let step = 0
  await page.route(`**/api/tasks/${i.task}`, r => rewrite(r, b => {
    const f = b.task.findings.find((f: { id: string }) => f.id === i.f.id)
    const open = { state: 'open', decided_by: null, decided_at: null, decided_note: null, decided_before: null, leads_to: [] }
    Object.assign(f, { text: 'the token is still taken after it has run out '.repeat(12), suggestion: { decision: 'reject', reason: 'rare' } }, step < 2 ? open : { state: 'accepted', decided_by: b.task.agent, decided_at: '2026-12-20T10:00:00Z', decided_note: 'real', decided_before: null, leads_to: [] })
    if (step === 0) delete f.notes
  }))
  // Three seconds are the page's; here they do not pass, so that "Undo" stays to be looked at.
  await page.addInitScript(() => { const real = window.setTimeout; window.setTimeout = ((f: () => void, ms?: number, ...a: unknown[]) => real(f, ms === 3000 ? 600_000 : ms, ...a)) as typeof window.setTimeout })
  await page.setViewportSize({ width: 1440, height: 900 })
  await openFlow(page, d, i.project, i.id, `&task=${i.task}&finding=${i.f.id}`)
  const row = panel(page, i.task).locator(`[data-finding="${i.f.id}"]`)
  const came = row.locator('[data-came]')
  const top = async (name: string) => { const [a, b] = [await row.boundingBox(), await row.getByRole('button', { name }).boundingBox()]; return [Math.round(b!.x - a!.x), Math.round(b!.y - a!.y), Math.round(a!.height)] }
  const comes = async (to: number, said: RegExp) => {
    step = to
    expect((await d.api.post(`/api/intents/${i.id}/edit`, { goal: `A goal changed, ${Math.random()}.` })).status).toBe(200)
    await expect(came).toHaveText(said)
    await settled(page)
  }
  await expect(row.locator('[data-decide]')).toBeVisible()
  await settled(page)
  for (const [name, all] of [['Accept', /new addition/], ['Undo', /new addition/]] as const) {
    const before = await top(name)
    await comes(1, all)
    // once: one layout, already still.
    expect(await top(name)).toEqual(before)
    await comes(2, /new addition.* · The decision changed/)
    // once: one layout, already still.
    expect(await top(name)).toEqual(before)
    if (name === 'Undo') break
    step = 0
    await page.reload()
    await expect(row.locator('[data-decide]')).toBeVisible()
    await expect(came).toHaveCount(0)
    await row.getByRole('button', { name: 'Accept' }).click()
    await expect(row.getByRole('button', { name: 'Undo' })).toBeVisible()
    await settled(page)
  }
  await came.click()
  await expect(row.locator('li img')).toHaveCount(1)
  await expect(row).toContainText('Note: real')
  await row.getByRole('button', { name: 'Undo' }).click()
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

// The service's own record, from the page: held, taken back, sent; then over the teamlead's.
test('the user decides an open finding with a note, puts one off, and changes a decision of the teamlead', async ({ page, d }) => {
  type F = { id: string; name: string; state: string; decided_by: string | null; decided_before: string | null; decided_note: string | null }
  const { project, intent, line } = await idleTeamlead(d)
  await workersStopped(d, { project, id: intent })
  const lead = async (path: string, body: object) => expect((await d.api.post('/api/chat/post', { place: `intent:${intent}`, to: 'teamlead', text: `call POST ${path} ${JSON.stringify(body)}` })).status).toBe(200)
  await lead(`/api/intents/${intent}/tasks`, { kind: 'tests', line, title: 'try all of it', text: 'all of it' })
  const made = async () => (await d.api.get<{ items: { id: string; title: string; state: string }[] }>(`/api/intents/${intent}/tasks`)).items.find(t => t.title === 'try all of it')
  await expect.poll(async () => (await made())?.state).toBe('todo')
  const task = (await made())!.id
  await lead(`/api/tasks/${task}/start`, {})
  await expect.poll(async () => (await made())!.state).toBe('doing')
  await lead(`/api/tasks/${task}/deliver`, { note: 'tried', findings: ['it is slow', 'it breaks', 'it flickers'].map(text => ({ level: 'p2', text, impact: 'a wait', places: ['a.rs'] })) })
  await expect.poll(async () => (await made())!.state).toBe('delivered')
  const read = async () => (await d.api.get<{ task: { findings: F[] } }>(`/api/tasks/${task}`)).task.findings
  const [mine, theirs, later] = (await read()).map(f => f.id) as [string, string, string]
  await lead(`/api/findings/${theirs}/decide`, { decision: 'accepted', note: 'real' })
  const now = async (id: string) => { const f = (await read()).find(f => f.id === id)!; return [f.state, f.decided_by === 'user', f.decided_before, f.decided_note] }
  await expect.poll(() => now(theirs)).toEqual(['accepted', false, null, 'real'])

  await page.setViewportSize({ width: 1440, height: 900 })
  await openFlow(page, d, project, intent, `&task=${task}&finding=${mine}`)
  const row = (id: string) => panel(page, task).locator(`[data-finding="${id}"]`)
  await expect(row(mine).getByRole('button', { name: 'Revise' })).toBeDisabled()
  await expect(row(mine).locator('[data-decide]').getByRole('button')).toHaveText(['Accept', 'Revise', 'Reject', 'Defer'])
  await row(mine).getByRole('textbox').fill('use a set')
  await row(mine).getByRole('button', { name: 'Revise' }).click()
  await row(mine).getByRole('button', { name: 'Undo' }).click()
  await expect(row(mine).getByRole('textbox')).toHaveValue('use a set')
  await row(mine).getByRole('button', { name: 'Revise' }).click()
  await expect.poll(() => now(mine), { timeout: 15_000 }).toEqual(['revised', true, null, 'use a set'])
  await expect(row(mine).locator('[data-became]')).toContainText('Revise')
  await expect(row(mine).locator('[data-decide], [data-decision]')).toHaveCount(0)

  await row(later).locator('.fchev').click()
  await row(later).getByRole('button', { name: 'Defer' }).click()
  await expect.poll(() => now(later), { timeout: 15_000 }).toEqual(['deferred', true, null, null])
  await expect(row(later).locator('[data-became]')).toContainText('Deferred by you')

  await row(theirs).locator('.fchev').click()
  await expect(row(theirs)).toContainText('You can decide differently')
  await row(theirs).getByRole('button', { name: 'Reject' }).click()
  await expect.poll(() => now(theirs), { timeout: 15_000 }).toEqual(['rejected', true, 'accepted', null])
  await expect(row(theirs).locator('[data-became]')).toContainText('Rejected by you')
  await expect(row(theirs)).toContainText('Before you changed it: accepted')
})

// The service's own record, from the page: a line and a picture added to a task and to a finding, then the task dropped.
test('the user adds to a task and to a finding, and marks the task no longer needed', async ({ page, d }) => {
  type Note = { by: string; text: string; files?: { name: string }[] }
  type T = { state: string; dropped?: { by: string; why: string }; notes: Note[]; findings: { id: string; notes: Note[] }[] }
  const { project, intent, line } = await idleTeamlead(d)
  await workersStopped(d, { project, id: intent })
  const lead = async (path: string, body: object) => expect((await d.api.post('/api/chat/post', { place: `intent:${intent}`, to: 'teamlead', text: `call POST ${path} ${JSON.stringify(body)}` })).status).toBe(200)
  const made = async (title: string) => (await d.api.get<{ items: { id: string; title: string; state: string }[] }>(`/api/intents/${intent}/tasks`)).items.find(t => t.title === title)
  await lead(`/api/intents/${intent}/tasks`, { kind: 'tests', line, title: 'try all of it', text: 'all of it' })
  await expect.poll(async () => (await made('try all of it'))?.state).toBe('todo')
  const tests = (await made('try all of it'))!.id
  await lead(`/api/tasks/${tests}/start`, {})
  await expect.poll(async () => (await made('try all of it'))!.state).toBe('doing')
  await lead(`/api/tasks/${tests}/deliver`, { note: 'tried', findings: [{ level: 'p2', text: 'it is slow', impact: 'a wait', places: ['a.rs'] }] })
  await expect.poll(async () => (await made('try all of it'))!.state).toBe('delivered')
  await lead(`/api/intents/${intent}/tasks`, { kind: 'implement', line, title: 'export it', text: 'A button that saves the list.' })
  await expect.poll(async () => (await made('export it'))?.state).toBe('todo')
  const task = (await made('export it'))!.id
  const now = async (id: string) => (await d.api.get<{ task: T }>(`/api/tasks/${id}`)).task
  const finding = (await now(tests)).findings[0]!.id
  const brief = (notes: Note[]) => notes.map(n => [n.by, n.text, (n.files ?? []).map(f => f.name)])

  await page.setViewportSize({ width: 1440, height: 900 })
  await openFlow(page, d, project, intent, `&task=${tests}&finding=${finding}`)
  const row = panel(page, tests).locator(`[data-finding="${finding}"]`)
  await row.getByRole('button', { name: 'Add to this finding' }).click()
  await row.getByRole('textbox', { name: 'Add to this finding' }).fill('With an empty list too')
  await row.getByRole('button', { name: 'Add', exact: true }).click()
  await expect(row).toContainText('You added')
  await expect.poll(async () => brief((await now(tests)).findings[0]!.notes)).toEqual([['user', 'With an empty list too', []]])

  await openFlow(page, d, project, intent, `&task=${task}`)
  const p = panel(page, task), foot = p.locator('[data-foot]')
  await foot.getByRole('button', { name: 'Add to what it asks' }).click()
  await foot.getByRole('textbox').fill('As CSV')
  await foot.locator('input[type="file"]').setInputFiles({ name: 'shot.png', mimeType: 'image/png', buffer: Buffer.from('a picture') })
  await foot.getByRole('button', { name: 'Add', exact: true }).click()
  await expect(p.locator('[data-io="input"]')).toContainText('You added to what it asks')
  await expect(p.locator('[data-io="input"] li').filter({ hasText: 'As CSV' }).locator('img, a, button').first()).toBeVisible()
  await expect.poll(async () => brief((await now(task)).notes)).toEqual([['user', 'As CSV', ['shot.png']]])

  await foot.getByRole('button', { name: 'No longer needed' }).click()
  await foot.getByRole('textbox').fill('nobody asks for it')
  await foot.getByRole('button', { name: 'Mark no longer needed' }).click()
  await foot.getByRole('button', { name: 'Undo' }).click()
  await expect(foot.getByRole('textbox')).toHaveValue('nobody asks for it')
  // once: taken back, it was never sent.
  expect((await now(task)).state).toBe('todo')
  await foot.getByRole('button', { name: 'Mark no longer needed' }).click()
  await expect.poll(async () => { const t = await now(task); return [t.state, t.dropped?.by, t.dropped?.why] }, { timeout: 15_000 }).toEqual(['dropped', 'user', 'nobody asks for it'])
  await expect(foot).toContainText('You marked it no longer needed')
  await expect(foot).toContainText('nobody asks for it')
  // Opened anew, it is said over its input.
  await page.reload()
  await expect(p.locator('[data-dropped]')).toContainText('nobody asks for it')
  await expect(foot).toHaveCount(0)
})

const REVIEWERS = {
  en: { 'code-review': ['Code', 'Code review'], 'security-review': ['Sec.', 'Security review'], 'architecture-review': ['Arch.', 'Architecture review'] },
  'zh-CN': { 'code-review': ['代码', '代码 review'], 'security-review': ['安全', '安全审查'], 'architecture-review': ['架构', '架构审查'] },
  ja: { 'code-review': ['コード', 'コードレビュー'], 'security-review': ['安全', 'セキュリティレビュー'], 'architecture-review': ['構造', 'アーキテクチャレビュー'] },
} as const
for (const [lang, words] of Object.entries(REVIEWERS)) {
  test(`a blind review with an agent and a long number says whose it is, whole on hover and on focus (${lang})`, async ({ page, d }) => {
    const i = await busiest(d)
    const three = i.tasks.filter(t => t.agent).slice(0, 3)
    expect(three).toHaveLength(3)
    const of = Object.keys(words) as (keyof typeof words)[]
    await page.route(`**/api/intents/${i.id}/tasks`, r => rewrite(r, b => {
      // Under way: a done one has no agent's mark.
      for (const t of b.items) {
        const k = three.findIndex(x => x.id === t.id)
        if (k >= 0) Object.assign(t, { kind: 'review', subkind: of[k], blind: true, no: 567 + k, state: 'doing' })
      }
    }))
    await page.route(`**/api/intents/${i.id}`, r => rewrite(r, b => { b.intent.no = 1234 }))
    await signIn(page, d)
    await page.evaluate(l => localStorage.setItem('workriver.lang', l), lang)
    await openFlow(page, d, i.project, i.id)
    for (const [k, t] of three.entries()) {
      await page.goto(`${new URL(page.url()).origin}/p/${i.project}/i/${i.id}?view=flow&task=${t.id}`)
      const [short, full] = words[of[k]!]
      const at = node(page, t.id)
      await expect(at).toContainText(`i1234#${567 + k}`)
      const word = at.locator('.kd [aria-hidden]')
      await expect(word).toHaveText(short)
      await expect(at.locator('.who')).toBeVisible()
      // Nothing of the word is cut, nothing lies over it, and the line stays in the node.
      await expect.poll(() => at.evaluate(el => {
        const box = (q: string) => el.querySelector(q)!.getBoundingClientRect()
        const [kd, bl, who, all] = [box('.kd'), box('.bl'), box('.who'), el.getBoundingClientRect()]
        const text = (q: string) => { const r = document.createRange(); r.selectNodeContents(el.querySelector(q)!); return r.getBoundingClientRect().width }
        const cut = text('.kd [aria-hidden]') > kd.width + 0.5 || text('.bl') > bl.width + 0.5
        return { cut, over: kd.right > who.left + 0.5, out: Math.max(who.right, bl.right) > all.right || bl.bottom > all.bottom }
      })).toEqual({ cut: false, over: false, out: false })
      const tip = page.locator('[data-slot="tooltip-content"]', { hasText: full })
      await at.hover()
      await expect(tip).toBeVisible()
      await page.mouse.move(2, 2, { steps: 5 })
      await expect(tip).toHaveCount(0)
      await page.keyboard.press('Tab')
      await at.focus()
      await expect(tip).toBeVisible()
    }
    await page.unrouteAll({ behavior: 'ignoreErrors' })
  })
}

/** A role of the page's colours, as it is computed. */
const role = (page: Page, name: string) =>
  page.evaluate(name => {
    const probe = document.body.appendChild(document.createElement('i'))
    probe.style.color = `var(${name})`
    const is = getComputedStyle(probe).color
    probe.remove()
    return is
  }, name)

test("a commit that names no task has a node of its own once its code arrives, takes its task there, and stands in that task's Output until it is let go", async ({ page, d }) => {
  const c = codeLine(d.data)
  makeRepository(d.data)
  // Its machine is given its lines again, and looks.
  await d.bounce()
  await copied(d, c)
  const tasks = (await d.api.get<{ items: (Task & { kind: string })[] }>(`/api/intents/${c.intent}/tasks`)).items
  const t = tasks.find(t => t.line === c.line && t.kind === 'implement')!
  await page.setViewportSize({ width: 1440, height: 1600 })
  await openFlow(page, d, c.project, c.intent)
  // A task of its line is under way: no gap to close yet.
  const loose = page.locator('.fnode[data-look="quiet"]')
  await expect(loose).toHaveCount(2)
  await expect(page.locator('.fnode[data-look="loose"], .mini-loose')).toHaveCount(0)
  await expect(page.locator('.mini-quiet')).toHaveCount(2)
  await expect(loose.first()).toHaveCSS('border-style', 'dashed')
  await expect(loose.first()).toHaveCSS('border-color', await role(page, '--flow-line'))
  await expect(page.locator('.mini-quiet').first()).toHaveCSS('fill', await role(page, '--line-2'))
  await expect(loose.first()).toContainText('Commit')
  await expect(loose.first()).toContainText('the app now')
  const places = () => page.locator('.fnode:not([data-look="quiet"])').evaluateAll(ns => ns.map(n => (n.closest('.react-flow__node') as HTMLElement).style.transform))
  const before = await places()
  await loose.first().click()
  await expect(page).toHaveURL(/[?&]commit=[0-9a-f]{40}$/)
  const at = page.locator('[data-loose]')
  await expect(at.locator('[data-panel-head]')).toContainText('Commit · ')
  await expect(at).toContainText('the app now · 5 files')
  // Its conversation is the channel's: it has no thread.
  await expect(page.locator('[data-box]')).toBeVisible()
  await at.getByRole('combobox', { name: 'It belongs to task' }).click()
  await page.getByRole('option').filter({ hasText: new RegExp(`^i\\d+#${t.no} `) }).click()
  await at.locator('[data-owner]').click()
  const output = panel(page, t.id).locator('[data-io="output"]')
  await expect(output.locator('[data-commit]')).toContainText('the app now · 5 files')
  await expect(output.locator('[data-commit]')).toContainText('linked by hand')
  await expect(loose).toHaveCount(1)
  await expect.poll(places).toEqual(before)
  await output.getByRole('button', { name: 'Unlink' }).click()
  await expect(output.locator('[data-commit]')).toHaveCount(0)
  await expect(loose).toHaveCount(2)
})

test.describe('with a task of its line handed in and none under way', () => {
  test.use({ seeded: { profile: 'small', options: { before: makeRepository, edit: "update task set state = 'delivered' where state = 'doing';" } } })
  test('a commit that names no task is a gap to close: red in the flow and the small map, and its panel says so', async ({ page, d }) => {
    const c = codeLine(d.data)
    await copied(d, c)
    await page.setViewportSize({ width: 1440, height: 1600 })
    await openFlow(page, d, c.project, c.intent)
    const loose = page.locator('.fnode[data-look="loose"]')
    await expect(loose).toHaveCount(2)
    await expect(page.locator('.mini-loose')).toHaveCount(2)
    await expect(loose.first()).toHaveCSS('border-color', await role(page, '--del'))
    await expect(page.locator('.mini-loose').first()).toHaveCSS('fill', await role(page, '--del'))
    await expect(page.locator('.fnode[data-look="quiet"]')).toHaveCount(0)
    await loose.first().click()
    const at = page.locator('[data-loose]')
    await expect(at.locator('[data-panel-head]')).toContainText('Unregistered · ')
    // Given to a task here, it is no gap any more.
    await page.getByRole('combobox', { name: 'It belongs to task' }).click()
    await page.getByRole('option').first().click()
    await expect(at.locator('[data-owner]')).toBeVisible()
    await expect(at.locator('[data-panel-head]')).toContainText('Commit · ')
    await expect(at).not.toContainText('names no task')
    await expect(loose).toHaveCount(1)
  })
})

test('before any code arrives a task says what the code page says; a commit linked as soon as it is made is there once its code arrives', async ({ page, d }) => {
  const c = codeLine(d.data)
  const t = (await d.api.get<{ items: (Task & { kind: string })[] }>(`/api/intents/${c.intent}/tasks`)).items.find(t => t.line === c.line && t.kind === 'implement')!
  await page.setViewportSize({ width: 1440, height: 1600 })
  await signIn(page, d)
  const at = `${new URL(page.url()).origin}/p/${c.project}/i/${c.intent}`
  await page.goto(`${at}?view=code`)
  const none = page.locator('[data-no-code-yet]')
  await expect(none).toBeVisible()
  const words = (await none.textContent())!
  await page.goto(`${at}?view=flow&task=${t.id}`)
  const output = panel(page, t.id).locator('[data-io="output"]')
  await expect(output).toContainText(words)

  // Its machine is given its lines again, and looks: the page reads what has arrived by itself.
  await d.bounce(() => makeRepository(d.data))
  const loose = page.locator('.fnode[data-look="quiet"]')
  await expect(loose).toHaveCount(2, { timeout: 30_000 })
  const hash = commitMore(c, 'later.ts', 'export const later = 1\n')
  const link = (commit: string) => d.api.post(`/api/tasks/${t.id}/commits`, { commit })
  expect((await link(hash)).body).toMatchObject({ commit: hash, checked: false })
  // Written wrong: recorded, and nowhere to be seen.
  expect((await link('0'.repeat(40))).body).toMatchObject({ checked: false })
  await d.bounce()
  await output.locator('[data-act="redraw"]').click({ timeout: 30_000 })
  await expect(output.locator('[data-commit]')).toHaveText([/^later\.ts added · 1 file .*linked by hand/])
  await expect(output).not.toContainText(words)
  await expect(loose).toHaveCount(2)
})

test('the_first_draw_draws_only_the_nodes_in_view', async ({ page, d }) => {
  const i = await busiest(d)
  // From the page's first moment: the most nodes the document ever held at once.
  await page.addInitScript(() => {
    const w = window as unknown as { mostNodes: number }
    w.mostNodes = 0
    new MutationObserver(() => (w.mostNodes = Math.max(w.mostNodes, document.querySelectorAll('.react-flow__node').length))).observe(document, { subtree: true, childList: true })
  })
  await openFlow(page, d, i.project, i.id)
  await expect(page.locator('.fnode').first()).toBeVisible()
  await settled(page)
  // once: what the page recorded.
  const most = await page.evaluate(() => (window as unknown as { mostNodes: number }).mostNodes)
  expect(most, 'some nodes drawn').toBeGreaterThan(0)
  expect(most, `${i.tasks.length} tasks, not all in view: never all drawn`).toBeLessThan(i.tasks.length)
})

for (const [lang, said] of [
  ['ja', { node: 'Enter または Space でタスクを選び', edge: 'の後', role: '依存関係', minimap: 'グラフの概要' }],
  ['zh-CN', { node: '按 Enter 或空格选中这个任务', edge: '之后', role: '依赖', minimap: '图的概览' }],
] as const)
  test(`the_graphs_words_are_in_the_pages_language_${lang}`, async ({ page, d }) => {
    const i = await busiest(d)
    await page.addInitScript(l => localStorage.setItem('workriver.lang', l), lang)
    await openFlow(page, d, i.project, i.id)
    await expect(page.locator('.fnode').first()).toBeVisible()
    await expect(page.locator('[id^="react-flow__node-desc"]')).toContainText(said.node)
    await expect(page.locator('[id^="react-flow__node-desc"]')).not.toContainText(/delete|select a node/i)
    await expect(page.locator('.react-flow__minimap title')).toHaveText(said.minimap)
    const edge = page.locator('.react-flow__edge').first()
    await expect(edge).toHaveAttribute('aria-roledescription', said.role)
    await expect(edge).toHaveAttribute('aria-label', new RegExp(said.edge))
  })

test('a_scripted_agents_delivery_redraws_its_node_only', async ({ page, d }) => {
  const { project, intent: id, lead, line } = await idleTeamlead(d)
  const tasks = async () => (await d.api.get<{ items: (Task & { title: string })[] }>(`/api/intents/${id}/tasks`)).items
  const before = await tasks()
  // A task of the teamlead's own, made and started by it: the scripted teamlead adds it, then
  // delivers it, as its command line would (A8's `call` lines).
  await workersStopped(d, { project, id })
  const post = (text: string) => d.api.post('/api/chat/post', { place: `intent:${id}`, to: 'teamlead', text })
  expect((await post(`call POST /api/intents/${id}/tasks {"kind": "implement", "line": "${line}", "title": "scripted", "text": "x"}`)).status).toBe(200)
  await expect.poll(tasks).toHaveLength(before.length + 1)
  const made = (await tasks()).find(t => t.title === 'scripted')!
  // The graph draws only visible nodes. Open the new task by its address.
  await openFlow(page, d, project, id, `&task=${made.id}`)
  await expect(node(page, made.id)).toBeInViewport()
  expect((await post(`call POST /api/tasks/${made.id}/start {}`)).status).toBe(200)
  await expect(node(page, made.id)).toHaveAttribute('data-look', 'doing')
  const w = await watchNodes(page)
  const reads: string[] = []
  page.on('request', r => r.url().includes('/api/') && reads.push(new URL(r.url()).pathname))
  expect((await post(`call POST /api/tasks/${made.id}/deliver {"note": "done"}`)).status).toBe(200)
  await expect(node(page, made.id)).toHaveAttribute('data-look', 'done')
  expect((await tasks()).find(t => t.id === made.id)).toMatchObject({ state: 'delivered', agent: lead })
  // once: what the page recorded.
  expect(await w.touched(), 'only its node is drawn again').toEqual([made.id])
  // once: the places at one instant, against those before.
  expect(await w.places(), 'nothing moved: nothing was laid out again').toEqual(w.before)
  expect(reads.filter(p => p.includes('/api/intents/') && p.endsWith('/tasks')), "the open intent's tasks, read again").not.toHaveLength(0)
})

test('a_change_of_the_open_intent_redraws_no_node', async ({ page, d }) => {
  // The change the dev build gives live under an open flow today: the user's own edit of the
  // intent (W9). The graph reads again (an intent's notice) and draws nothing again.
  const i = await busiest(d)
  await workersStopped(d, i)
  await openFlow(page, d, i.project, i.id)
  await settled(page)
  const w = await watchNodes(page)
  let tasks = 0
  page.on('request', r => new URL(r.url()).pathname === `/api/intents/${i.id}/tasks` && tasks++)
  expect((await d.api.post(`/api/intents/${i.id}/edit`, { goal: 'A goal changed under the open page.' })).status).toBe(200)
  await expect(page.locator('[data-goal]')).toContainText('A goal changed under the open page.')
  await settled(page)
  expect(tasks, 'the tasks were read again').toBeGreaterThan(0)
  // once: what the page recorded.
  expect(await w.touched(), 'no node drawn again').toEqual([])
  // once: the places at one instant, against those before.
  expect(await w.places()).toEqual(w.before)
})

for (const lang of ['en', 'zh-CN', 'ja'])
  test(`at 375 px one line with a long branch says where it stands, and its branch and base can be read whole (${lang})`, async ({ page, d }) => {
    const i = await busiest(d)
    const [branch, base] = [`feat/${'a'.repeat(64)}`, `release/${'b'.repeat(64)}`]
    await page.route(`**/api/intents/${i.id}`, r => rewrite(r, b => {
      const line = b.lines.find((l: { state: string }) => l.state === 'open')
      b.lines = [{ ...line, title: 'Embed the fonts', branch, base, standing: 'unreviewed' }]
      // Three requests' results stand beside it.
      b.merge_requests = ['x', 'y', 'z'].map(id => ({ id, line: line.id, intent: i.id, repository: line.repository, branch, head_sha: 'a'.repeat(40), state: 'withdrawn', result: null, shows: null }))
    }))
    await page.route(`**/api/projects/${i.project}`, r => rewrite(r, b => b.repositories.forEach((x: { name: string }) => (x.name = 'workriver'))))
    await page.addInitScript(l => localStorage.setItem('workriver.lang', l), lang)
    await page.setViewportSize({ width: 375, height: 800 })
    await signIn(page, d)
    await page.goto(`${new URL(page.url()).origin}/p/${i.project}/i/${i.id}?view=flow`)
    await page.locator('[data-width="narrow"] > nav button').nth(1).click()
    const key = page.locator('[data-line-key]')
    await expect(key).toContainText('workriver')
    // Drawn whole, by what the browser clips; so is what folds the key.
    const stands = key.locator('[data-stands] > :not(.invisible)')
    await expect(stands).toBeInViewport({ ratio: 1 })
    await expect(key.locator('[data-fold]')).toBeInViewport({ ratio: 1 })
    await expect(key.getByTitle(branch, { exact: true })).toBeInViewport()
    await stands.click()
    const strip = page.locator('[data-picked-line]')
    await expect(strip.locator('[data-end-line]')).toBeInViewport({ ratio: 1 })
    await expect.poll(() => strip.getByTitle('Embed the fonts').evaluate(e => e.scrollWidth - e.clientWidth), 'its name whole').toBe(0)
    await expect(strip.getByTitle(`${branch} ← ${base}`, { exact: true })).toBeInViewport()
    await page.unrouteAll({ behavior: 'ignoreErrors' })
  })

test('the_key_folds_and_is_remembered', async ({ page, d }) => {
  const i = await busiest(d)
  await openFlow(page, d, i.project, i.id)
  const key = page.locator('[data-line-key]')
  await expect(key).not.toHaveAttribute('data-folded', '')
  await expect(key.locator('[data-line]').first(), 'an intent with lines').toBeVisible()
  // A picked line marks its nodes and dims the rest; the folded key says it.
  const line = await key.locator('[data-line]').first().getAttribute('data-line')
  await key.locator(`[data-line="${line}"] button`).first().click()
  const ofLine = i.tasks.filter(t => t.line === line)
  const notOfLine = i.tasks.filter(t => t.line !== line)
  if (ofLine[0]) await expect(node(page, ofLine[0].id)).toHaveAttribute('data-mark', 'line')
  if (notOfLine[0]) await expect(node(page, notOfLine[0].id)).toHaveAttribute('data-mark', 'dim')
  await key.locator('[data-fold]').click()
  await expect(key).toHaveAttribute('data-folded', '')
  await expect(key).toContainText('·')
  // Esc shows every line again.
  await page.keyboard.press('Escape')
  if (notOfLine[0]) await expect(node(page, notOfLine[0].id)).not.toHaveAttribute('data-mark')
  // Kept across visits, and for every intent.
  await page.reload()
  await expect(page.locator('[data-line-key]')).toHaveAttribute('data-folded', '')
  const another = i.intents.find(x => x.id !== i.id && x.state === 'delegated')
  if (another) {
    await page.goto(`${new URL(page.url()).origin}/p/${i.project}/i/${another.id}?view=flow`)
    await expect(page.locator('[data-graph], [data-placeholder]').first()).toBeVisible()
    const k = page.locator('[data-line-key]')
    if (await k.count()) await expect(k).toHaveAttribute('data-folded', '')
  }
  // Opened again, it stays open.
  await page.goto(`${new URL(page.url()).origin}/p/${i.project}/i/${i.id}?view=flow`)
  await page.locator('[data-line-key] button').click()
  await expect(page.locator('[data-line-key]')).not.toHaveAttribute('data-folded', '')
  await page.reload()
  await expect(page.locator('[data-line-key] [data-line]').first()).toBeVisible()
  await expect(page.locator('[data-line-key]')).not.toHaveAttribute('data-folded', '')
})

test('the flow probe timestamps the delivered node in the page', async ({ page }) => {
  await page.setContent('<div class="fnode" data-task="mine" data-look="doing"></div>')
  await page.evaluate(watchDeliveredNode, 'mine')
  // once: nothing has changed on this page yet.
  expect(await page.evaluate(() => performance.getEntriesByName('delivered-node'))).toEqual([])
  const changed = await page.evaluate(() => {
    document.querySelector('.fnode')!.setAttribute('data-look', 'done')
    return performance.now()
  })
  const mark = await page.waitForFunction(() => performance.getEntriesByName('delivered-node')[0]?.startTime)
  // once: the mark waited for.
  expect(await mark.jsonValue()).toBeGreaterThanOrEqual(changed)
})

test('a design revision follows the review whose findings it answers without an after', async ({ page, d }) => {
  const { project, intent, line } = await idleTeamlead(d)
  await workersStopped(d, { project, id: intent })
  const path = `/api/intents/${intent}/tasks`
  const call = async (url: string, body: object) => expect((await d.api.post('/api/chat/post', { place: `intent:${intent}`, to: 'teamlead', text: `call POST ${url} ${JSON.stringify(body)}` })).status).toBe(200)
  const find = async (title: string) => (await d.api.get<{ items: (Task & { title: string })[] }>(path)).items.find(t => t.title === title)
  const add = async (title: string, fields: object) => {
    await call(path, { title, line, text: title, ...fields })
    await expect.poll(async () => (await find(title))?.state).toBe('todo')
    return (await find(title))!
  }
  const deliver = async (task: Task & { title: string }, fields: object) => {
    await call(`/api/tasks/${task.id}/start`, {})
    await call(`/api/tasks/${task.id}/deliver`, { note: task.title, ...fields })
    await expect.poll(async () => (await find(task.title))?.state).toBe('delivered')
    return (await d.api.get<{ task: { output: { id: string }; findings: { id: string }[] } }>(`/api/tasks/${task.id}`)).task
  }
  const design = await add('Design v1', { kind: 'design' })
  const first = await deliver(design, {})
  const review = (version: string) => ({ kind: 'review', subkind: 'architecture-review', reviews: version })
  const read = await add('Review v1', review(first.output.id))
  const { findings } = await deliver(read, { findings: ['No timeout', 'No retry', 'No fallback'].map(text => ({ level: 'p2', text, impact: 'A wait', places: ['design.md'] })) })
  const causes = findings.map(f => f.id)
  expect(causes).toHaveLength(3)
  for (const id of causes) await call(`/api/findings/${id}/decide`, { decision: 'accepted', note: 'Agreed' })
  const revision = await add('Design v2', { kind: 'design', revises: [first.output.id], causes })
  expect(revision.after).toEqual([])
  const second = await deliver(revision, { of: first.output.id })
  const again = await add('Review v2', review(second.output.id))
  // Keep the seed's other tasks from pushing these four outside React Flow's viewport.
  const chain = new Set([design.id, read.id, revision.id, again.id])
  await page.route(`**${path}`, r => rewrite(r, b => { b.items = b.items.filter((t: Task) => chain.has(t.id)) }))
  await page.setViewportSize({ width: 1440, height: 960 })
  await openFlow(page, d, project, intent)
  await expect(page.locator('.fnode')).toHaveCount(4)
  await expect(page.locator('.react-flow__edge')).toHaveCount(3)
  for (const [from, to] of [[design, read], [revision, again], [read, revision]] as const) {
    const edge = page.locator(`.react-flow__edge[data-id="${from.id}>${to.id}"]`)
    await expect(edge.locator('path.react-flow__edge-path')).toHaveCSS('stroke-dasharray', /^5(px)?, 4(px)?$/)
    await expect.poll(async () => (await node(page, to.id).boundingBox())!.y - (await node(page, from.id).boundingBox())!.y).toBeGreaterThan(0)
  }
})

test('a line is solid from the main prerequisite and dashed from any other, whatever flows; what flows is thicker; the legend opens on a press and never lies over the graph', async ({ page, d }) => {
  const { project, intent, line } = await idleTeamlead(d)
  await workersStopped(d, { project, id: intent })
  const find = async (title: string) => (await d.api.get<{ items: { id: string; title: string; state: string }[] }>(`/api/intents/${intent}/tasks`)).items.find(t => t.title === title)
  const call = async (path: string, body: object) => expect((await d.api.post('/api/chat/post', { place: `intent:${intent}`, to: 'teamlead', text: `call POST ${path} ${JSON.stringify(body)}` })).status).toBe(200)
  const add = async (title: string, after: string[]) => {
    await call(`/api/intents/${intent}/tasks`, { title, text: 'as said', kind: 'research', line, after })
    await expect.poll(async () => (await find(title))?.state).toBe('todo')
    return (await find(title))!.id
  }
  const [one, two] = [await add('Compare stores', []), await add('Compare prices', [])]
  const three = await add('Read the reports', [two, one])
  const last = await add('Weigh them', [three, one, two])
  await call(`/api/tasks/${three}/start`, {})
  await expect.poll(async () => (await find('Read the reports'))?.state).toBe('doing')
  await signIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${project}/i/${intent}?task=${three}`)
  const edge = (from: string, to: string) => page.locator(`.react-flow__edge[data-id="${from}>${to}"]`)
  const drawn = async (from: string, to: string, dash: string | RegExp, width: string, words: RegExp) => {
    const path = edge(from, to).locator('path.react-flow__edge-path')
    await expect(path).toHaveCSS('stroke-dasharray', dash)
    await expect(path).toHaveCSS('stroke-width', width)
    await expect(path).toHaveCSS('animation-name', 'none')
    await expect(edge(from, to)).toHaveAttribute('aria-label', words)
  }
  const dashes = /^5(px)?, 4(px)?$/
  await drawn(two, three, 'none', '3px', /, its main prerequisite$/)
  await drawn(one, three, dashes, '3px', /, not its main prerequisite$/)
  await drawn(three, last, 'none', '1.5px', /, its main prerequisite$/)
  for (const from of [one, two]) await drawn(from, last, dashes, '1.5px', /, not its main prerequisite$/)
  // Outside the graph, closed at first and after a reload; Esc closes it and not the panel, and so does a press elsewhere.
  const legend = page.getByRole('button', { name: 'Legend' }), lines = page.locator('.edge-key')
  await expect(legend).toBeVisible()
  await expect(page.locator('.react-flow').getByRole('button', { name: 'Legend' })).toHaveCount(0)
  await expect(lines).toHaveCount(0)
  await legend.click()
  await expect(lines).toHaveText(['Main prerequisite', 'Other prerequisite, review, finding or input', 'Flowing now', 'Waiting for you', 'Flowed'])
  await expect.poll(async () => {
    const [box, graph] = [await page.getByRole('dialog', { name: 'Legend' }).boundingBox(), await page.locator('.react-flow').boundingBox()]
    return box!.y + box!.height <= graph!.y
  }).toBe(true)
  await page.keyboard.press('Escape')
  await expect(lines).toHaveCount(0)
  await expect(page.locator(`[data-task-panel="${three}"]`)).toBeVisible()
  await legend.click()
  await expect(lines).toHaveCount(5)
  await pressOutside(page, () => page.locator(`[data-task-panel="${three}"]`).click({ position: { x: 5, y: 5 } }))
  await expect(lines).toHaveCount(0)
  await page.reload()
  await expect(legend).toBeVisible()
  await expect(lines).toHaveCount(0)
  // A gate put before the task under way: dashed and as thick as what flows, in the violet of "needs you", as the legend has it.
  await call(`/api/intents/${intent}/tasks`, { title: 'Sign in', text: 'as said', kind: 'gate', subkind: 'test', blocks: three })
  await expect.poll(async () => (await find('Sign in'))?.state).toBe('waiting')
  const gate = (await find('Sign in'))!.id
  await drawn(gate, three, dashes, '3px', /, not its main prerequisite$/)
  await drawn(two, three, 'none', '3px', /, its main prerequisite$/)
  await expect(page.locator(`.fnode[data-task="${three}"]`)).toContainText('waiting for you')
  const violet = await role(page, '--you')
  await expect(edge(gate, three).locator('path.react-flow__edge-path')).toHaveCSS('stroke', violet)
  await expect(edge(two, three).locator('path.react-flow__edge-path')).not.toHaveCSS('stroke', violet)
})

for (const from of ["a task's node", "its delivery's card in the chat"])
test(`a document's window opened from ${from} stays at its version when the next one comes, until a press`, async ({ page, d }) => {
  const i = await busiest(d)
  const t = i.tasks.find(t => t.state === 'delivered' && (t as Task & { kind: string }).kind === 'implement')!
  const doc = (version: number) => ({ id: `0193a000-0000-7000-8000-00000000000${version}`, doc: 1, version, title: `Take ${version}`, task: i.tasks[0]!.id, task_no: i.tasks[0]!.no, gate: false })
  let newest = 2
  await page.route(`**/api/tasks/${t.id}`, r => rewrite(r, b => { b.task.given = [{ id: 'g1', used: 'input', output: doc(1), newer: doc(newest) }] }))
  await page.route('**/api/outputs/*', r => {
    const v = Number(new URL(r.request().url()).pathname.at(-1))
    return r.fulfill({ json: { output: doc(v), text: Array.from({ length: 80 }, (_, k) => `Paragraph ${k + 1} of take ${v}.`).join('\n\n'), files: [{ id: `f${v}`, name: `take-${v}.txt`, mime: 'text/plain', size: 4 }] } })
  })
  await page.setViewportSize({ width: 1440, height: 900 })
  await openFlow(page, d, i.project, i.id)
  if (from === "a task's node") await node(page, t.id).click()
  else {
    // Shown, for it is to the teamlead.
    await page.evaluate(() => localStorage.setItem('workriver.next.agent-notices', 'show'))
    await page.goto(`${new URL(page.url()).origin}/p/${i.project}/i/${i.id}?view=agents&task=${t.id}`)
    await page.locator('aside').last().locator('[data-card="delivered"]').getByRole('button', { name: 'see the result' }).click()
  }
  await panel(page, t.id).getByRole('button', { name: 'v2 exists' }).click()
  const w = page.locator('[data-viewer]')
  const title = w.locator('[data-slot="dialog-title"]')
  const body = w.locator('[tabindex="0"]').filter({ has: page.locator('[data-output-body]') })
  await expect(w.getByText('Paragraph 40 of take 2.')).toBeAttached()
  await body.evaluate(e => (e.scrollTop = 700))
  const next = w.getByRole('button', { name: 'v3 exists' })
  await expect(next).toHaveCount(0)
  const at = () => w.evaluate(e => ({ title: e.querySelector('[data-slot="dialog-title"]')!.textContent, wide: e.querySelector('[data-slot="dialog-title"]')!.getBoundingClientRect().width, top: e.querySelector('[data-output-body]')!.parentElement!.scrollTop, text: e.querySelector('[data-output-body]')!.textContent }))
  // once: as it stood before the next version came.
  const was = await at()
  expect([was.title, was.top, was.text!.includes('take-2.txt')]).toEqual(['d1 v2 Take 2', 700, true])
  // Version 3 is handed in: the page reads the task again.
  newest = 3
  expect((await d.api.post(`/api/intents/${i.id}/edit`, { goal: `A goal changed, ${Math.random()}.` })).status).toBe(200)
  await expect(next).toBeVisible()
  await expect(next).toHaveText('v3')
  await settled(page)
  await expect.poll(at).toEqual(was)
  await next.click()
  await expect(title).toHaveText('d1 v3 Take 3')
  await expect(w.getByText('Paragraph 40 of take 3.')).toBeAttached()
  await expect(w.getByText('take-3.txt')).toBeAttached()
  await expect(next).toHaveCount(0)
  await expect(w).toBeFocused()
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})
