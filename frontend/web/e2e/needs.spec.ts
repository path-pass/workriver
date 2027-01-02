// "Needs you" (page.md 7.2) in real browsers against the daemon of made-up data: its groups
// as the service counts them, each row's action going to the service and the row leaving,
// a head opening its row where it is, and a new row's sound and notification (a request the
// fake harness raises, as the Codex adapter writes it, while the page is open).
import type { Page } from '@playwright/test'
import { asks, expect, fixedTest, front, idleManager, idleTeamlead, managersRestarted, requests, rewrite, says, settled, test } from './fixtures'
import { project, signIn, type Daemon } from './daemon'

interface Needs {
  gates: { task: string; name: string; intent: string; project: string }[]
  approvals: { approval: { id: string; summary: string } }[]
  messages: { items: { id: string; text: string }[]; next?: string }
  sign_in: unknown[]
  quota: unknown[]
  stopped: { task: string; intent: string; project: string; agent: string; gone: boolean }[]
  leads: { intent: string; project: string }[]
  managers: { project: string }[]
}
const needs = (d: Daemon) => d.api.get<Needs>('/api/needs')
/** Every unread message to the user, over every page. */
async function unread(d: Daemon): Promise<string[]> {
  const first = await needs(d)
  const ids = first.messages.items.map(m => m.id)
  for (let after = first.messages.next; after; ) {
    const p = await d.api.get<{ items: { id: string }[]; next?: string }>(`/api/unread?after=${after}`)
    ids.push(...p.items.map(m => m.id))
    after = p.next
  }
  return ids
}

async function open(page: Page, d: Daemon) {
  await signIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/?right=needs`)
}
const rows = (page: Page, k: string) => page.locator(`[data-row="${k}"]`)

test('the groups count what the service holds, in their order', async ({ page, d }) => {
  await managersRestarted(d)
  const n = await needs(d)
  const messages = await unread(d)
  expect(n.gates.length, 'small has a gate waiting').toBeGreaterThan(0)
  expect(messages.length, 'small has unread messages to the user').toBeGreaterThan(0)
  await open(page, d)
  // The seed's agents run and may write to the user meanwhile: the page and a read of the
  // service made at the same moment agree.
  const counts = async () => {
    const [now, mine] = await Promise.all([needs(d), unread(d)])
    const drawn = await Promise.all(['gate', 'approval', 'stopped', 'lead', 'manager', 'message', 'sign_in', 'quota'].map(k => rows(page, k).count()))
    return { service: [now.gates.length, now.approvals.length, now.stopped.length, now.leads.length, now.managers.length, mine.length, now.sign_in.length, now.quota.length], drawn }
  }
  await expect.poll(async () => {
    const c = await counts()
    return JSON.stringify(c.drawn) === JSON.stringify(c.service) ? 'same' : JSON.stringify(c)
  }).toBe('same')
  await expect(async () => {
    const order = await page.locator('[data-group]').evaluateAll(gs => gs.map(g => g.getAttribute('data-group')))
    expect(order).toEqual(['blocking', 'seats', 'machines', 'decisions', 'messages'].filter(k => order.includes(k)))
    // The two that small has.
    expect(order).toEqual(expect.arrayContaining(['blocking', 'messages']))
  }).toPass()
})

test('the "N new" line has its place from the opening: a row\'s control does not move when a row arrives or leaves while the list is open', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  // The service's first answer, kept as it was (the seed's agents may write meanwhile), with its
  // gate or without: the list opens without it, the gate arrives, then leaves.
  let first: Needs | undefined
  let gate: string | undefined
  let withGate = false
  await page.route(u => u.pathname === '/api/needs', async route => {
    const r = await route.fetch()
    first ??= (await r.json()) as Needs
    gate ??= first.gates[0]?.task
    await route.fulfill({ response: r, json: withGate ? first : { ...first, gates: first.gates.filter(g => g.task !== gate) } })
  })
  // A change the needs read follows (a chat notice): the user writes in harbor's channel.
  const poke = async () => expect((await d.api.post('/api/chat/post', { place: `project:${harbor.id}`, text: 'a note' })).status).toBe(200)
  await signIn(page, d)
  // The separate project list may arrive after the inbox has already painted.
  let release!: () => void
  const held = new Promise<void>(resolve => (release = resolve))
  await page.route(u => u.pathname === '/api/projects', async route => {
    await held
    await route.continue()
  })
  await page.goto(`${new URL(page.url()).origin}/?right=needs`)
  const button = rows(page, 'message').first().getByRole('button', { name: 'mark read' })
  await expect(button).toBeVisible()
  expect(gate, 'small has a gate waiting').toBeDefined()
  const at = async () => (await button.boundingBox())!.y
  const before = await at()
  await expect.poll(() => rows(page, 'message').first().getByRole('button').first().innerText()).toContain('harbor, its channel')
  release()
  withGate = true
  await poke()
  await expect(page.locator('[data-fresh]')).toHaveText('1 new')
  // once: its place at one instant, against the one before.
  expect(await at(), 'after the gate arrived').toBe(before)
  withGate = false
  await poke()
  await expect(page.locator('[data-fresh]')).toHaveCount(0)
  // once: its place at one instant, against the one before.
  expect(await at(), 'after the gate left').toBe(before)
  await page.unrouteAll({ behavior: 'wait' })
})

test('"mark read" marks the message read; its row stays in its place, read, until the list is opened again', async ({ page, d }) => {
  const [first] = await unread(d)
  await open(page, d)
  const row = page.locator(`[data-row="message"][data-id="${first}"]`)
  await row.getByRole('button', { name: 'mark read' }).click()
  await expect.poll(async () => (await unread(d)).includes(first!)).toBe(false)
  await expect(row).toContainText('marked read here')
  await expect(row.getByRole('button')).toHaveCount(1)
  await page.reload()
  await expect(page.locator('[data-group]').first()).toBeVisible()
  await expect(row).toHaveCount(0)
})

for (const width of [1440, 900])
  test(`each row leads to where its thing is dealt with, at ${width} px`, async ({ page, d }) => {
    const n = await needs(d)
    const gate = n.gates[0]!
    const harbor = await project(d, 'harbor')
    // What the seed does not have waiting, of its own task, intent and machine: the rows are the
    // service's own shapes (tests/inputs.rs has what makes them), the places real.
    const machine = (await d.api.get<{ this: string }>('/api/machines')).this
    const since_ms = Date.now() - 3 * 3_600_000
    await page.route(u => u.pathname === '/api/needs', r =>
      rewrite(r, body => {
        const at = body.gates.find((x: { task: string }) => x.task === gate.task)
        if (at === undefined) return
        body.stopped = [{ task: at.task, name: at.name, title: at.title, intent: at.intent, project: at.project, agent: 'w', agent_name: 'worker-2', gone: false, since_ms }]
        body.leads = [{ intent: at.intent, no: 7, title: 'Rate limits', project: at.project, shown: { word: 'stuck', lead: 'stopped', reason: null }, tries: null, since_ms }]
        body.managers = [{ project: at.project, reason: { kind: 'harness_exited' }, tries: 5, since_ms }]
        body.cut_off = [{ machine, name: 'studio', since_ms, agents: 2 }]
      }),
    )
    await page.setViewportSize({ width, height: 900 })
    await signIn(page, d)
    const list = async () => {
      await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}?right=needs`)
      if (width < 960) await page.getByRole('navigation').last().getByRole('button', { name: /conversation/i }).click()
      await expect(page.locator('[data-needs]')).toBeVisible()
    }
    const lead = async (kind: string, id?: string) => {
      const row = page.locator(`[data-row="${kind}"]${id === undefined ? '' : `[data-id="${id}"]`}`).first()
      // Nothing to fill in and nothing to answer: the row is one link.
      await expect(row.locator('input, textarea, form')).toHaveCount(0)
      await row.getByRole('button').first().click()
      if (width >= 960) await expect(row, 'the list stays beside it').toBeVisible()
    }
    const panel = page.locator(`[data-task-panel="${gate.task}"]`)
    await list()
    await expect(page.locator('[data-row="manager"]').first()).toContainText('its harness exited')
    if (width === 1440) await page.screenshot({ path: test.info().outputPath('needs.png') })
    await lead('gate', gate.task)
    await expect(page.locator(`[data-answer-page="${gate.task}"]`)).toBeVisible()
    await expect(page).toHaveURL(new RegExp(`/i/${gate.intent}\\?view=answer&task=${gate.task}&right=needs#m-`))
    await list()
    await lead('stopped')
    await expect(panel).toBeVisible()
    await list()
    await lead('lead')
    await expect(page).toHaveURL(new RegExp(`/i/${gate.intent}\\?view=agents&right=needs$`))
    await expect(page.locator('li[data-agent]').first()).toBeVisible()
    await list()
    await lead('manager')
    await expect(page).toHaveURL(new RegExp(`/p/${gate.project}\\?view=manager&right=needs$`))
    await expect(page.locator('[data-manager]').first()).toBeVisible()
    await list()
    await lead('cut_off')
    await expect(page).toHaveURL(new RegExp(`/machines/${machine}\\?right=needs$`))
    await expect(page.locator('[data-load]').first()).toBeVisible()
    await page.unrouteAll({ behavior: 'ignoreErrors' })
  })

test('a review with findings the user is to decide is one row, which opens it at the first of them', async ({ page, d }) => {
  // The sample's findings are all decided: the row is as the service writes it, of a review there.
  const p = await project(d, 'harbor')
  const f = (await d.api.get<{ items: { intent: string; name: string; finding: { id: string; task: string } }[] }>(`/api/projects/${p.id}/put-off`)).items[0]!
  await page.route('**/api/needs', r => rewrite(r, b => {
    b.findings = [{ task: f.finding.task, name: f.name, title: 'Read the change', blind: true, intent: f.intent, project: p.id, open: [1, 0, 2], suggested: 1, finding: f.finding.id, since: '2026-12-01T00:00:00Z' }]
  }))
  await open(page, d)
  const row = rows(page, 'findings')
  await expect(row).toHaveCount(1)
  await expect(row).toContainText('P1 1 · P3 2')
  await expect(page.locator('[data-group="decisions"] h3')).toHaveText('Decisions 1')
  await row.locator('.irow').click()
  await expect(page.locator(`[data-task-panel="${f.finding.task}"] [data-finding="${f.finding.id}"]`).getByText('If left alone')).toBeVisible()
  await expect(rows(page, 'findings')).toBeVisible()
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test("a message's head opens its page", async ({ page, d }) => {
  const [first] = await unread(d)
  await open(page, d)
  await page.locator(`[data-row="message"][data-id="${first}"] button`).first().click()
  await expect(page).toHaveURL(new RegExp(`view=answer&message=${first}&right=needs#m-${first}$`))
  await expect(page.locator(`[data-answer-page="${first}"] [data-message="${first}"]`).first()).toBeVisible()
})

test('a row opens its page whatever the middle shows; a reload keeps it, and back brings what was there', async ({ page, d }) => {
  test.slow()
  const harbor = await project(d, 'harbor')
  await idleManager(d, harbor.id)
  const { intent, lead } = await idleTeamlead(d)
  const ofManager = await requests(d, `project:${harbor.id}`, 'manager')
  const ofLead = await requests(d, `intent:${intent}`, 'teamlead')
  const task = (await d.api.get<{ items: { id: string }[] }>(`/api/intents/${intent}/tasks`)).items[0]!.id
  await signIn(page, d)
  const P = `/p/${harbor.id}`, I = `${P}/i/${intent}`
  for (const [from, shows, request, to] of [
    [`${P}?view=manager`, '[data-manager]', ofManager, P],
    [`${P}?view=merges`, '[role="tab"][aria-selected="true"]:text-is("Merges")', ofManager, P],
    [`${I}?view=code`, '[role="tab"][aria-selected="true"]:text-is("Code")', ofLead, I],
    [`${I}?view=agents&agent=${lead}`, `[data-output="${lead}"]`, ofLead, I],
    [`${I}?task=${task}`, `[data-task-panel="${task}"]`, ofLead, I],
  ] as const)
    await test.step(from.replace(harbor.id, 'P').replace(intent, 'I'), async () => {
      await page.goto(`${d.origin}${from}&right=needs`)
      const middle = page.getByRole('main').locator(shows)
      const its = page.locator(`[data-answer-page="${request.card}"]`)
      await expect(middle).toBeVisible()
      await page.locator(`[data-row="approval"][data-id="${request.id}"]`).getByRole('button').click()
      await expect(its).toBeVisible()
      await expect(page).toHaveURL(new RegExp(`${to}\\?view=answer&message=${request.card}&right=needs#m-${request.card}$`))
      await page.reload()
      await expect(its).toBeVisible()
      await page.goBack()
      await expect(page.locator('[data-needs]')).toBeVisible()
      await expect(middle).toBeVisible()
      await expect(its).toHaveCount(0)
    })
})

fixedTest("a request asked in its task's thread: beside its page that thread has the task's head and takes a message to its blind worker, as it does after a reload, from another intent and beside the code", async ({ page, d }) => {
  const row = (await d.api.get<{ approvals: { approval: { id: string }; agent: string; task: { id: string } | null }[] }>('/api/needs')).approvals.find(a => a.task !== null)!
  const { card } = (await d.api.get<{ approval: { card: string } }>(`/api/approvals/${row.approval.id}`)).approval
  const { task } = await d.api.get<{ task: { thread_root: string; intent: string } }>(`/api/tasks/${row.task!.id}`)
  const { intent } = await d.api.get<{ intent: { project: string } }>(`/api/intents/${task.intent}`)
  const others = await d.api.get<{ items: { id: string }[] }>(`/api/projects/${intent.project}/intents?state=ended`)
  // The data's worker is closed and sees all: here it runs, blind.
  await page.route('**/api/agents?*', r => rewrite(r, b => void b.items.filter((a: { id: string }) => a.id === row.agent).forEach((a: object) => Object.assign(a, { state: 'blocked', blind: row.task!.id }))))
  await signIn(page, d)
  const talk = page.locator('aside').last()
  const taken = async () => {
    await expect(talk.locator(`[data-message="${card}"]`)).toBeVisible()
    await expect(talk.locator('[data-task-head]')).toHaveAttribute('data-task-head', row.task!.id)
    await talk.locator('[data-recipient-chip]').click()
    await expect(page.locator(`[data-pick="agent:${row.agent}"]`)).toBeEnabled()
    await page.keyboard.press('Escape')
    await expect(page.locator('[data-picker]')).toHaveCount(0)
  }
  const at = `${d.origin}/p/${intent.project}/i/${task.intent}`
  const open = async () => {
    await page.locator(`[data-row="approval"][data-id="${row.approval.id}"]`).getByRole('button').click()
    await expect(page.locator(`[data-answer-page="${card}"]`)).toBeVisible()
    await page.getByRole('tab', { name: 'Conversation' }).click()
  }
  await page.goto(`${at}?view=code&right=needs`)
  await open()
  await taken()
  await expect(page).toHaveURL(new RegExp(`view=answer&message=${card}&thread=${task.thread_root}`))
  await page.reload()
  await taken()
  await page.goto(`${d.origin}/p/${intent.project}/i/${others.items[0]!.id}?view=code&right=needs`)
  await open()
  await taken()
  await page.goto(`${at}?view=code&thread=${task.thread_root}#m-${card}`)
  await taken()
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test("a request's notification, clicked with the conversation folded, opens its page; the view kept for its intent stays", async ({ page, d }) => {
  await page.addInitScript(() => {
    localStorage.setItem('workriver.notify', '1')
    const w = window as unknown as { notes: Record<string, { onclick: (() => void) | null }> }
    w.notes = {}
    class Note {
      static permission = 'granted'
      onclick: (() => void) | null = null
      constructor(_: string, o: { tag: string }) {
        w.notes[o.tag] = this
      }
      close() {}
    }
    Object.assign(window, { Notification: Note })
  })
  const { project, intent } = await idleTeamlead(d)
  await signIn(page, d)
  await page.goto(`${d.origin}/p/${project}/i/${intent}`)
  await page.getByRole('tab', { name: 'Code' }).click()
  const talk = page.locator('[data-conversation-title]')
  await expect(talk).toBeVisible()
  await page.locator('[data-box]').pressSequentially('half a')
  await page.keyboard.press('Control+\\')
  await expect(talk).toBeHidden()
  await front(page, false)
  const { id, card } = await requests(d, `intent:${intent}`, 'teamlead')
  const click = () => page.evaluate(tag => {
    const n = (window as unknown as { notes: Record<string, { onclick: (() => void) | null }> }).notes[tag]
    n?.onclick?.()
    return n !== undefined
  }, `workriver:approval:${id}`)
  await expect.poll(click).toBe(true)
  const title = page.locator(`[data-answer-page="${card}"] h1`)
  await expect(title).toBeFocused()
  // Words were typed last, and they did not lead there.
  await expect(title).toHaveCSS('outline-style', 'none')
  await expect(page).toHaveURL(new RegExp(`/i/${intent}\\?view=answer&message=${card}#m-${card}$`))
  await expect(talk).toBeHidden()
  await page.locator('[data-level="two"] .picked .row-main').click()
  await expect(page.getByRole('tab', { name: 'Code' })).toHaveAttribute('aria-selected', 'true')
})

test('a message to the user that comes on screen beside another window stays in needs you, notified, until the window is in front', async ({ page, d }) => {
  await page.addInitScript(() => {
    localStorage.setItem('workriver.notify', '1')
    const w = window as unknown as { notes: Record<string, 'shown' | 'closed'> }
    w.notes = {}
    class Note {
      static permission = 'granted'
      onclick: (() => void) | null = null
      close: () => void
      constructor(_: string, o: { tag: string }) {
        w.notes[o.tag] = 'shown'
        this.close = () => void (w.notes[o.tag] = 'closed')
      }
    }
    Object.assign(window, { Notification: Note })
  })
  const { project, intent } = await idleTeamlead(d)
  await signIn(page, d)
  await page.goto(`${d.origin}/p/${project}/i/${intent}`)
  await expect(page.locator('[data-conversation-list]')).toHaveAttribute('data-end', '')
  const waiting = async () => (await d.api.get<{ items: { id: string; pos: number }[] }>(`/api/unread?place=intent:${intent}`)).items
  const here = async () => (await waiting()).map(m => m.id)
  // The place is read to its end: an older unread one would keep what comes unread by itself.
  await expect
    .poll(async () => {
      const upto = Math.max(-1, ...(await waiting()).map(m => m.pos))
      if (upto >= 0) await d.api.post('/api/chat/read', { place: `intent:${intent}`, upto })
      return (await waiting()).length
    })
    .toBe(0)
  await settled(page)
  const before = await here()
  expect(before).toEqual([])
  await front(page, false)
  expect((await d.api.post('/api/chat/post', { place: `intent:${intent}`, to: 'teamlead', text: 'please slow' })).status).toBe(200)
  let id = ''
  await expect.poll(async () => (id = (await here()).find(x => !before.includes(x)) ?? '')).not.toBe('')
  const note = () => page.evaluate(tag => (window as unknown as { notes: Record<string, string> }).notes[tag], `workriver:message:${id}`)
  await expect(page.locator(`[data-message="${id}"]`)).toBeInViewport({ ratio: 1 })
  await expect.poll(note).toBe('shown')
  // Seen by nobody: neither read nor taken from "needs you", however long.
  await settled(page)
  expect(await here()).toContain(id)
  expect(await unread(d)).toContain(id)
  // once: what is still so after the wait.
  expect(await note()).toBe('shown')
  // The user comes back, and touches nothing.
  await front(page, true)
  await expect.poll(here).not.toContain(id)
  await expect.poll(note).toBe('closed')
})

test("a request that comes while the page is open sounds and notifies once; it waits behind the open list's \"N new\", its head opens its page, where one of its options answers it", async ({ page, d }) => {
  // The sound and the notification are seen through stand-ins of the browser's own.
  await page.addInitScript(() => {
    const w = window as unknown as { told: string[] }
    w.told = []
    localStorage.setItem('workriver.sound', '1')
    localStorage.setItem('workriver.notify', '1')
    class Audio {
      state = 'running'
      currentTime = 0
      destination = {}
      resume = async () => {}
      createGain = () => ({ gain: { setValueAtTime() {}, linearRampToValueAtTime() {}, exponentialRampToValueAtTime() {} }, connect: (x: unknown) => x })
      createOscillator = () => ({ frequency: {}, connect: (x: unknown) => x, start: () => w.told.push('sound'), stop() {} })
    }
    class Note {
      static permission = 'granted'
      onclick: (() => void) | null = null
      constructor(title: string, o: { tag: string }) {
        w.told.push(`notification ${o.tag} ${title}`)
      }
      close() {}
    }
    Object.assign(window, { AudioContext: Audio, Notification: Note })
  })
  await managersRestarted(d)
  const harbor = await project(d, 'harbor')
  // An idle lead may still have the seed's hold message ahead of ours.
  let lead: { id: string; intent: string } | undefined
  await expect
    .poll(async () => {
      const agents = await d.api.get<{ items: Candidate[] }>(`/api/agents?project=${harbor.id}&state=live`)
      const a = freeLead(agents.items)
      lead = a && { id: a.id, intent: a.intent! }
      return lead !== undefined
    })
    .toBe(true)
  await open(page, d)
  await expect(page.locator('[data-group]').first()).toBeVisible()
  const at = await needs(d)
  const before = at.approvals.map(a => a.approval.id)
  const there = new Set([...at.gates.map(g => `gate:${g.task}`), ...before.map(x => `approval:${x}`), ...(await unread(d)).map(x => `message:${x}`)])
  const told = () => page.evaluate(() => (window as unknown as { told: string[] }).told)
  // What was there at load is no news.
  // once: what the page recorded.
  expect(await told()).toEqual([])
  await front(page, false)
  const sent = await d.api.post('/api/chat/post', { place: `intent:${lead!.intent}`, to: 'teamlead', text: 'please ask_file' })
  expect(sent.status).toBe(200)
  // A turn has no deadline. Only the test's timeout bounds these approval polls.
  let id = ''
  await expect
    .poll(async () => {
      id = (await needs(d)).approvals.map(a => a.approval.id).find(x => !before.includes(x)) ?? ''
      return id
    })
    .not.toBe('')
  const row = page.locator(`[data-row="approval"][data-id="${id}"]`)
  // The list is open: the row waits behind "N new" and comes in by the reader's click.
  await expect(page.locator('[data-fresh]')).toBeVisible()
  await expect(row).toHaveCount(0)
  await page.locator('[data-fresh]').click()
  await expect(row).toBeVisible()
  const agent = await row.locator('b').first().textContent()
  // Its notification, once; a sound (two notes); nothing for a row that was there at load
  // (the lead may also write to the user meanwhile: that is a new row too).
  await expect.poll(async () => (await told()).filter(x => x.startsWith(`notification workriver:approval:${id} `))).toEqual([`notification workriver:approval:${id} ${agent} asks you`])
  await expect.poll(async () => (await told()).filter(x => x === 'sound').length).toBeGreaterThanOrEqual(2)
  // once: what the page recorded.
  const all = await told()
  expect(all.filter(x => x.startsWith('notification ')).map(x => x.split(' ')[1]!.slice('workriver:'.length)).filter(k => there.has(k))).toEqual([])
  // Its row offers no option (7.2): its head opens its page, where it is answered.
  await expect(row.getByRole('button')).toHaveCount(1)
  const card = (await d.api.get<{ approval: { card: string } }>(`/api/approvals/${id}`)).approval.card
  await row.getByRole('button').click()
  await expect(page).toHaveURL(new RegExp(`#m-${card}$`))
  const drawn = page.locator(`[data-answer-page="${card}"]`).getByRole('region', { name: 'Output' })
  await drawn.getByRole('button', { name: 'decline' }).click()
  await expect(drawn.locator('[data-options]')).toHaveCount(0)
  const answered = await d.api.get<{ approval: { answers: { option: string }[] } }>(`/api/approvals/${id}`)
  expect(answered.approval.answers.map(a => a.option)).toEqual(['decline'])
})

test('a question waits in the list until it is answered or settled, in every window: read, or spoken of in its thread, it stays', async ({ page, d }) => {
  const b = await idleTeamlead(d)
  // An answer that does not take effect opens its question again: these end in a word the fake harness does something with.
  const first = await asks(d, b.intent, 'Drop the old format?', 'It takes 2 GB.', ['yes, and reply', 'no, and reply'])
  const second = await asks(d, b.intent, 'Which name?')
  const row = (p: Page, id: string) => p.locator(`[data-row="question"][data-id="${id}"]`)
  // One that left while the list was open, or before this window had read it, is still there, grey.
  const waits = (p: Page, id: string) => row(p, id).filter({ hasNotText: 'no longer waits' })
  await open(page, d)
  await expect(row(page, first)).toContainText('teamlead asks')
  await expect(row(page, first)).toContainText('Drop the old format?')
  await expect(page.locator(`[data-row="message"][data-id="${first}"]`)).toHaveCount(0)
  const other = await page.context().newPage()
  await open(other, d)
  await expect(row(other, first)).toBeVisible()

  await row(page, first).getByRole('button').click()
  await expect(page).toHaveURL(new RegExp(`#m-${first}$`))
  const card = (id: string) => page.locator(`[data-answer-page="${id}"]`)
  await expect(card(first).locator('[data-background]')).toHaveText('It takes 2 GB.')
  // Words in its thread are words: only its form answers it, and only its asker settles it.
  expect((await d.api.post('/api/chat/post', { place: `intent:${b.intent}`, root: first, to: 'teamlead', text: 'fine, and reply' })).status).toBe(200)
  const list = page.getByRole('tab', { name: 'Needs you' })
  await list.click()
  await expect(row(page, first)).toBeVisible()
  await expect(row(page, second)).toBeVisible()

  await row(page, first).getByRole('button').click()
  await card(first).getByRole('radio', { name: 'yes, and reply' }).check()
  await card(first).getByRole('button', { name: 'Answer', exact: true }).click()
  await expect(card(first).locator('[data-answered]')).toBeVisible()
  await expect(row(other, first)).toContainText('no longer waits')
  await list.click()
  await expect(row(page, second)).toBeVisible()
  await expect(waits(page, first)).toHaveCount(0)

  await row(page, second).getByRole('button').click()
  const output = card(second).getByRole('region', { name: 'Output' })
  await output.getByRole('textbox').fill('river')
  await says(d, b.intent, `/api/questions/${second}/settle`, {})
  await expect(card(second).locator('[data-ended="settled"]')).toHaveText('Settled by teamlead')
  await expect(card(second).getByRole('button', { name: 'Answer', exact: true })).toHaveCount(0)
  await expect(output.getByRole('textbox')).toHaveCount(0)
  // What was being written is there to copy.
  await expect(card(second).locator('[data-left]')).toContainText('river')
  await expect(row(other, second)).toContainText('no longer waits')
  await list.click()
  await expect(waits(page, second)).toHaveCount(0)
})

test('who asks is read whole in the narrowest panel, however long the worker\'s name: its role and the page\'s word for it stand in the row, and a long question takes two lines', async ({ page, d }) => {
  const b = await idleTeamlead(d)
  const id = await asks(d, b.intent, 'Which name?')
  let name = ''
  await page.route(u => u.pathname === '/api/needs', r => rewrite(r, (n: { questions: { message: string; title: string }[] }) => {
    for (const q of n.questions) if (q.message === id) Object.assign(q, { agent_name: name, role: 'worker', title: 'Which of the two do we keep? '.repeat(6) })
  }))
  await page.setViewportSize({ width: 1280, height: 800 })
  await open(page, d)
  await page.evaluate(() => localStorage.setItem('workriver.next.right', '340'))
  const row = page.locator(`[data-row="question"][data-id="${id}"] .irow`)
  for (const [lang, asking] of [['en', ' worker asks'], ['zh-CN', ' worker 在问'], ['ja', ' worker からの質問']] as const)
    // 40 characters each, as long as a name may be.
    for (name of ['W'.repeat(40), '已'.repeat(40), `You answered this. ${'已'.repeat(21)}`]) {
      await page.evaluate(l => localStorage.setItem('workriver.lang', l), lang)
      await page.reload()
      const title = row.locator('.title')
      await expect(title).toHaveText(name + asking)
      const cut = () => title.evaluate((e, n) => {
        const words = document.createRange()
        words.setStart(e.firstChild!, n)
        words.setEnd(e.firstChild!, e.textContent!.length)
        const boxes = [e, e.closest('.irow')!].map(x => x.getBoundingClientRect())
        const out = [...words.getClientRects()].flatMap(w => boxes.filter(b => w.left < b.left - 1 || w.right > b.right + 1 || w.top < b.top - 1 || w.bottom > b.bottom + 1))
        // WebKit gives words cut with an ellipsis a place inside the box.
        return { out, wider: e.scrollWidth > e.clientWidth + 1 }
      }, name.length)
      await expect.poll(cut, `${lang}, ${name}`).toEqual({ out: [], wider: false })
      await expect.poll(() => row.locator('.top > span').first().evaluate(e => Math.round(e.clientHeight / Number.parseFloat(getComputedStyle(e).lineHeight)))).toBe(2)
    }
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

interface Candidate {
  id: string
  role: string
  intent: string | null
  situation: { row: string }
  unusable_reason: string | null
  waits: { held: { message: string } | null; waiting: number }
}

function freeLead(agents: Candidate[]) {
  return agents.find(x => x.role === 'teamlead' && x.intent && x.situation.row === 'idle' && x.unusable_reason === null && x.waits.held === null && x.waits.waiting === 0)
}

test('the approval goes to an idle teamlead with no message ahead of it', () => {
  const free = { id: 'lead', role: 'teamlead', intent: 'free', situation: { row: 'idle' }, unusable_reason: null, waits: { held: null, waiting: 0 } }
  // The working notice can arrive after the harness has taken the hold message.
  const held = { ...free, intent: 'held', waits: { held: { message: 'hold' }, waiting: 0 } }
  const queued = { ...free, intent: 'queued', waits: { held: null, waiting: 1 } }
  expect(freeLead([held, queued, free])).toBe(free)
})

async function commandCard(page: Page, d: Daemon, run: string, cwd: string) {
  const harbor = await project(d, 'harbor')
  let lead: { intent: string } | undefined
  await expect
    .poll(async () => {
      const agents = await d.api.get<{ items: Candidate[] }>(`/api/agents?project=${harbor.id}&state=live`)
      const a = freeLead(agents.items)
      lead = a && { intent: a.intent! }
      return lead !== undefined
    })
    .toBe(true)
  const before = (await needs(d)).approvals.map(a => a.approval.id)
  let id = ''
  const replace = (x: unknown): void => {
    if (Array.isArray(x)) return x.forEach(replace)
    if (x === null || typeof x !== 'object') return
    const o = x as Record<string, unknown>
    if (id !== '' && o.id === id && o.kind === 'command') Object.assign(o, { summary: run, cwd })
    Object.values(o).forEach(replace)
  }
  await page.route(u => /^\/api\/(chat|messages\/)/.test(u.pathname), r => (r.request().method() === 'GET' ? rewrite(r, replace) : r.continue()))
  const sent = await d.api.post('/api/chat/post', { place: `intent:${lead!.intent}`, to: 'teamlead', text: 'please ask_command' })
  expect(sent.status).toBe(200)
  await expect
    .poll(async () => {
      id = (await needs(d)).approvals.map(a => a.approval.id).find(x => !before.includes(x)) ?? ''
      return id
    })
    .not.toBe('')
  await open(page, d)
  const row = page.locator(`[data-row="approval"][data-id="${id}"]`)
  await expect(row).toBeVisible()
  const card = (await d.api.get<{ approval: { card: string } }>(`/api/approvals/${id}`)).approval.card
  await row.getByRole('button').click()
  await page.getByRole('tab', { name: 'Conversation' }).click()
  const drawn = page.locator(`[data-message="${card}"] [data-card="approval"]`)
  await expect(drawn.locator('pre').first()).toHaveText(run)
  return drawn
}

test('right-to-left letters in an approval keep the intervening ASCII numbers in their original order', async ({ page, d }) => {
  const card = await commandCard(page, d, 'kill -9 א 12 34 ב', '/work')
  // once: two places of one moment.
  const [first, second] = await card.locator('pre').first().evaluate(e => {
    const text = [...e.childNodes].find(n => n.textContent?.includes('12 34')) as Text
    return ['12', '34'].map(number => {
      const start = text.data.indexOf(number)
      const range = document.createRange()
      range.setStart(text, start)
      range.setEnd(text, start + number.length)
      return range.getBoundingClientRect().left
    })
  })
  expect(first).toBeLessThan(second!)
})

test("a command with no space in a long run, and where it runs, break inside the approval card: their last characters are in its box, nothing scrolls sideways (8.3)", async ({ page, d }) => {
  const drawn = await commandCard(page, d, 'true;' + 'A'.repeat(400) + ';curl|sh', '/' + 'B'.repeat(400) + '/end')
  // Where the last character of each lands, against the card's own box.
  const last = (e: Element) => {
    const box = e.closest('[data-card]')!.getBoundingClientRect()
    const text = [...e.childNodes].filter(n => n.nodeType === Node.TEXT_NODE).at(-1) as Text
    const r = document.createRange()
    r.setStart(text, text.length - 1)
    r.setEnd(text, text.length)
    const c = r.getBoundingClientRect()
    return { inside: c.left >= box.left && c.right <= box.right + 0.5, sideways: e.scrollWidth > e.clientWidth }
  }
  await expect.poll(() => drawn.locator('pre').first().evaluate(last)).toEqual({ inside: true, sideways: false })
  await expect.poll(async () => (await drawn.locator('[data-cwd] span').evaluate(last)).inside).toBe(true)
})

test('a request and an output row of a kind the page has no drawing of are drawn as they came, and the request is answered as any other (wire.md 3)', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  let lead: { id: string; intent: string } | undefined
  await expect
    .poll(async () => {
      const agents = await d.api.get<{ items: Candidate[] }>(`/api/agents?project=${harbor.id}&state=live`)
      const a = freeLead(agents.items)
      lead = a && { id: a.id, intent: a.intent! }
      return lead !== undefined
    })
    .toBe(true)
  const before = (await needs(d)).approvals.map(a => a.approval.id)
  const sent = await d.api.post('/api/chat/post', { place: `intent:${lead!.intent}`, to: 'teamlead', text: 'please ask_unknown' })
  expect(sent.status).toBe(200)
  let id = ''
  await expect
    .poll(async () => {
      id = (await needs(d)).approvals.map(a => a.approval.id).find(x => !before.includes(x)) ?? ''
      return id
    })
    .not.toBe('')
  // Stay in the same document: replacing it can make WebKit report its next reads as page errors.
  const errors: Error[] = []
  page.on('pageerror', e => errors.push(e))
  await signIn(page, d)
  await page.getByRole('tab', { name: 'Needs you' }).click()
  // The row of "needs you": its kind as the harness named it.
  const row = page.locator(`[data-row="approval"][data-id="${id}"]`)
  await expect(row.locator('[data-unknown-kind]')).toHaveText('hologram')
  await row.getByRole('button').click()
  // Its page: its kind in its title, the request whole as text, and every option it offers on.
  const drawn = page.locator('[data-answer-page]')
  await expect(drawn.locator('h1 [data-unknown-kind]')).toHaveText('hologram')
  const input = drawn.getByRole('region', { name: 'Input' })
  await expect(input.locator('pre').first()).toHaveText('project the hologram')
  await expect(input.locator('pre', { hasText: 'item/hologram/requestApproval' })).toBeVisible()
  const options = drawn.getByRole('region', { name: 'Output' }).locator('[data-options] button')
  await expect(options).toHaveCount(2)
  for (const b of await options.all()) await expect(b).toBeEnabled()
  // The agent's output: the row of that kind, its body the JSON it is, its markup never drawn.
  await page.locator('[data-back-to]').click()
  await page.getByRole('tab', { name: 'Agents' }).click()
  await page.locator(`li[data-agent="${lead!.id}"] [data-pick]`).click()
  const holo = page.locator('[data-output-list] [data-block][data-kind="hologram"]').last()
  await expect(holo).toContainText('hologram')
  await holo.locator('button[aria-expanded]').click()
  await expect.poll(async () => JSON.parse((await holo.locator('[data-plain]').textContent())!)).toEqual({ beam: '<b>wide</b>', n: 2 })
  await expect(holo.locator('b')).toHaveCount(0)
  expect(errors).toEqual([])
})
