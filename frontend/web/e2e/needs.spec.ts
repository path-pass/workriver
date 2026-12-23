// "Needs you" (page.md 7.2) in real browsers against the daemon of made-up data: its groups
// as the service counts them, each row's action going to the service and the row leaving,
// a head opening its row where it is, and a new row's sound and notification (a request the
// fake harness raises, as the Codex adapter writes it, while the page is open).
import type { Page, Request } from '@playwright/test'
import { expect, managersRestarted, rewrite, test } from './fixtures'
import { project, signIn, type Daemon } from './daemon'

interface Needs {
  gates: { task: string; name: string; intent: string }[]
  approvals: { approval: { id: string; summary: string } }[]
  messages: { items: { id: string; text: string }[]; next?: string }
  sign_in: unknown[]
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

/**
 * The page's errors from now on, its `goto` the only way to another document. Left out is only
 * what WebKit reports as a page error when a navigation cancels a read the earlier document had
 * sent ("Fetch API cannot load <url> due to access control checks."): one per such read that
 * failed, matched by its address. Every other error counts, one thrown while a new document
 * starts too.
 */
function pageErrors(page: Page) {
  const errors: Error[] = []
  const reads: Request[] = []
  let earlier: Request[] = []
  page.on('pageerror', e => errors.push(e))
  page.on('request', r => reads.push(r))
  return {
    goto: async (url: string) => {
      earlier = [...reads]
      await page.goto(url)
    },
    own: () => {
      const cancelled = earlier.filter(r => r.failure() !== null).map(r => r.url())
      return errors
        .filter(e => {
          const k = cancelled.findIndex(u => `${e.message}\n${e.stack ?? ''}`.includes(`cannot load ${u} due to access control checks`))
          if (k < 0) return true
          cancelled.splice(k, 1)
          return false
        })
        .map(e => e.message)
    },
  }
}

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
    const drawn = await Promise.all(['gate', 'approval', 'message', 'sign_in'].map(k => rows(page, k).count()))
    return { service: [now.gates.length, now.approvals.length, mine.length, now.sign_in.length], drawn }
  }
  await expect.poll(async () => {
    const c = await counts()
    return JSON.stringify(c.drawn) === JSON.stringify(c.service) ? 'same' : JSON.stringify(c)
  }).toBe('same')
  const order = await page.locator('[data-group]').evaluateAll(gs => gs.map(g => g.getAttribute('data-group')))
  expect(order).toEqual(['gates', 'approvals', 'messages', 'signIn'].filter(k => order.includes(k)))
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
  const head = await rows(page, 'message').first().getByRole('button').first().innerText()
  release()
  expect(head).toContain('harbor, its channel')
  withGate = true
  await poke()
  await expect(page.locator('[data-fresh]')).toHaveText('1 new')
  expect(await at(), 'after the gate arrived').toBe(before)
  withGate = false
  await poke()
  await expect(page.locator('[data-fresh]')).toHaveCount(0)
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

test("a gate's pass answers it; its row stays in its place, answered, until the list is opened again", async ({ page, d }) => {
  const [g] = (await needs(d)).gates
  await open(page, d)
  const row = page.locator(`[data-row="gate"][data-id="${g!.task}"]`)
  await row.getByRole('button', { name: 'pass' }).click()
  await expect.poll(async () => (await needs(d)).gates.map(x => x.task).includes(g!.task)).toBe(false)
  await expect(row).toContainText('answered here')
  await expect(row.getByRole('button')).toHaveCount(1)
  await page.reload()
  await expect(page.locator('[data-group]').first()).toBeVisible()
  await expect(row).toHaveCount(0)
})

test("a message's head opens its conversation at it", async ({ page, d }) => {
  const [first] = await unread(d)
  await open(page, d)
  await page.locator(`[data-row="message"][data-id="${first}"] button`).first().click()
  await expect(page).toHaveURL(new RegExp(`#m-${first}$`))
  await expect(page.locator(`[data-message="${first}"]`).first()).toBeVisible()
})

test("a request that comes while the page is open sounds and notifies once; it waits behind the open list's \"N new\", its head opens its card, where one of its options answers it", async ({ page, d }) => {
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
  expect(await told()).toEqual([])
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
  const all = await told()
  expect(all.filter(x => x === 'sound').length).toBeGreaterThanOrEqual(2)
  expect(all.filter(x => x.startsWith('notification ')).map(x => x.split(' ')[1]!.slice('workriver:'.length)).filter(k => there.has(k))).toEqual([])
  // Its row offers no option (7.2): its head opens its card, where it is answered.
  await expect(row.getByRole('button')).toHaveCount(1)
  const card = (await d.api.get<{ approval: { card: string } }>(`/api/approvals/${id}`)).approval.card
  await row.getByRole('button').click()
  await expect(page).toHaveURL(new RegExp(`#m-${card}$`))
  const drawn = page.locator(`[data-message="${card}"]`)
  await drawn.getByRole('button', { name: 'decline' }).click()
  await expect(drawn.locator('[data-options]')).toHaveCount(0)
  const answered = await d.api.get<{ approval: { answers: { option: string }[] } }>(`/api/approvals/${id}`)
  expect(answered.approval.answers.map(a => a.option)).toEqual(['decline'])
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
  const drawn = page.locator(`[data-message="${card}"] [data-card="approval"]`)
  await expect(drawn.locator('pre').first()).toHaveText(run)
  return drawn
}

test('right-to-left letters in an approval keep the intervening ASCII numbers in their original order', async ({ page, d }) => {
  const card = await commandCard(page, d, 'kill -9 א 12 34 ב', '/work')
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
  expect((await drawn.locator('pre').first().evaluate(last)).inside).toBe(true)
  expect((await drawn.locator('pre').first().evaluate(last)).sideways).toBe(false)
  expect((await drawn.locator('[data-cwd] span').evaluate(last)).inside).toBe(true)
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
  await signIn(page, d)
  // The page's errors from before the page this case opens starts.
  const errors = pageErrors(page)
  await errors.goto(`${new URL(page.url()).origin}/?right=needs`)
  // The row of "needs you": its kind as the harness named it.
  const row = page.locator(`[data-row="approval"][data-id="${id}"]`)
  await expect(row.locator('[data-unknown-kind]')).toHaveText('hologram')
  const card = (await d.api.get<{ approval: { card: string } }>(`/api/approvals/${id}`)).approval.card
  await row.getByRole('button').click()
  // The card: its kind as its head, the request whole as text, and every option it offers on.
  const drawn = page.locator(`[data-message="${card}"] [data-card="approval"]`)
  await expect(drawn.locator('[data-unknown-kind]')).toHaveText('hologram')
  await expect(drawn.locator('pre').first()).toHaveText('project the hologram')
  await expect(drawn.locator('pre', { hasText: 'item/hologram/requestApproval' })).toBeVisible()
  await expect(drawn.locator('[data-options] button')).toHaveCount(2)
  for (const b of await drawn.locator('[data-options] button').all()) await expect(b).toBeEnabled()
  // The agent's output: the row of that kind, its body the JSON it is, its markup never drawn.
  await errors.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${lead!.intent}?view=agents&agent=${lead!.id}`)
  const holo = page.locator('[data-output-list] [data-block][data-kind="hologram"]').last()
  await expect(holo).toContainText('hologram')
  await holo.locator('button[aria-expanded]').click()
  expect(JSON.parse((await holo.locator('[data-plain]').textContent())!)).toEqual({ beam: '<b>wide</b>', n: 2 })
  await expect(holo.locator('b')).toHaveCount(0)
  expect(errors.own()).toEqual([])
})
