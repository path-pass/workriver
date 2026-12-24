// What the user sees of a second machine in each of its states (page.md 4, 5.3, 6.2, 7.2, 9),
// in three pages left open, one per language: two real machine services, the data service's
// clock held by the test, the page's minute brought by the test. Nothing waits two minutes.
import { spawn, type ChildProcess } from 'node:child_process'
import { existsSync, mkdirSync, renameSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import type { BrowserContext, Locator, Page } from '@playwright/test'
import type { Agent, IntentLine, Machines, Needs } from '../src/next/api/wire'
import { BINARY, endAgents, endChild, project, signIn, type Daemon } from './daemon'
import { expect, fixedTest, stopManagers } from './fixtures'

const ID = '0c9d1f5e-3b7a-4c11-9a52-6e0f7b1d2a34'
const TWO_MINUTES = 120_000
const LANGS = ['en', 'zh-CN', 'ja'] as const
type Lang = (typeof LANGS)[number]
type Words = Record<Lang, string | RegExp>

/** The second machine: its own directory and home, the first one's harnesses. */
class Second {
  child: ChildProcess | null = null
  readonly data: string
  readonly d: Daemon
  constructor(d: Daemon, name = 'mini') {
    this.d = d
    this.data = join(d.dir, name)
    for (const dir of [this.data, `${this.data}-home`]) mkdirSync(dir, { mode: 0o700 })
    writeFileSync(join(this.data, 'workriver.json'), JSON.stringify({ machine_id: ID, machine_name: name, socket: join(d.data, 'api.sock'), page_port: 0 }), { mode: 0o600 })
  }
  start() {
    this.child = spawn(BINARY, ['machine', '--data', this.data, '--port', '0'], {
      env: { HOME: `${this.data}-home`, PATH: process.env.PATH, TMPDIR: process.env.TMPDIR, SHELL: '/bin/sh' },
      stdio: 'ignore',
    })
  }
  async connect() {
    this.start()
    await this.is(true)
  }
  /** Killed, as when its power goes: also while it is held still. */
  async cut() {
    const gone = new Promise(ok => this.child!.once('exit', ok))
    this.child!.kill('SIGKILL')
    await gone
    // On record, not only unbound: the link is gone a moment before the time is written.
    await expect.poll(async () => { const m = await this.row(); return !m.connected && m.heard_at_ms !== null && m.heard_at_ms !== undefined }).toBe(true)
  }
  is = (connected: boolean) => expect.poll(async () => (await this.row()).connected).toBe(connected)
  row = async () => (await this.d.api.get<Machines>('/api/machines')).items.find(m => m.id === ID)!
  async end() {
    await endChild(this.child)
    await endAgents(this.data)
  }
}

/** The data service's clock, held; the pages' own goes with it. */
class Clock {
  private readonly from = Date.now()
  at = this.from
  readonly d: Daemon
  readonly pages: Page[]
  constructor(d: Daemon, pages: Page[]) {
    this.d = d
    this.pages = pages
  }
  /** Returns once the service has taken it. */
  async pass(ms: number) {
    this.at += ms
    const file = join(this.d.data, 'clock')
    writeFileSync(`${file}.new`, String(this.at))
    renameSync(`${file}.new`, file)
    await expect.poll(() => existsSync(file)).toBe(false)
  }
  /** The pages' minute comes, at the service's time. */
  async minute() {
    for (const p of this.pages) await p.evaluate(ms => (window as unknown as { minute(ms: number): void }).minute(ms), this.at - this.from)
  }
}

/** Run in the page before it loads: its language, what it copied, and its one timer of shown
 *  times (lib/clock.ts), which alone waits for the next whole minute of the time just read. */
function prepare(lang: string) {
  localStorage.setItem('workriver.lang', lang)
  const w = window as unknown as { minute(ms: number): void; copied: string[] }
  w.copied = []
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async (t: string) => void w.copied.push(t) } })
  const real = Date.now.bind(Date)
  let ahead = 0
  let read = 0
  Date.now = () => (read = real() + ahead)
  const later = window.setTimeout.bind(window)
  const cancel = window.clearTimeout.bind(window)
  const held = new Map<number, () => void>()
  let id = 0
  window.setTimeout = ((fn: TimerHandler, ms?: number, ...a: unknown[]) => {
    if (typeof fn !== 'function' || ms !== 60_000 - (read % 60_000)) return later(fn, ms, ...a)
    held.set(--id, () => fn(...a))
    return id
  }) as typeof window.setTimeout
  window.clearTimeout = ((h?: number) => {
    if (h === undefined || !held.delete(h)) cancel(h)
  }) as typeof window.clearTimeout
  w.minute = ms => {
    ahead = ms
    const due = [...held.values()]
    held.clear()
    for (const run of due) run()
  }
}

/** One page per language, all of one session. */
async function open(context: BrowserContext, page: Page, d: Daemon, path: string) {
  await signIn(page, d)
  const pages: Page[] = []
  for (const lang of LANGS) {
    const p = await context.newPage()
    await p.addInitScript(prepare, lang)
    await p.goto(d.origin + path)
    pages.push(p)
  }
  await page.close()
  return pages
}

const each = async (pages: Page[], at: (p: Page) => Locator, words: Words) => {
  for (const [i, p] of pages.entries()) await expect(at(p)).toContainText(words[LANGS[i]!])
}
const none = async (pages: Page[], at: (p: Page) => Locator) => {
  for (const p of pages) await expect(at(p)).toHaveCount(0)
}
const goto = async (pages: Page[], url: string) => {
  for (const p of pages) await p.goto(url)
}
const card = (p: Page) => p.locator(`[data-machine-card="${ID}"]`)
const footer = (p: Page) => p.locator('[data-trouble]')
/** In the orange of its ground: the dark left column's, or the light middle's. */
const orange = async (l: Locator, name: 'text-hold' | 'text-hold-ink') => {
  const [is, hold] = await l.evaluate((el, name) => {
    const probe = el.ownerDocument.createElement('i')
    probe.className = name
    el.parentElement!.append(probe)
    const both = [getComputedStyle(el).color, getComputedStyle(probe).color]
    probe.remove()
    return both
  }, name)
  expect(is).toBe(hold)
}

async function visibility(page: Page, state: 'hidden' | 'visible') {
  await page.evaluate(s => {
    Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => s })
    Object.defineProperty(document, 'hidden', { configurable: true, get: () => s === 'hidden' })
    document.dispatchEvent(new Event('visibilitychange'))
  }, state)
}

const test = fixedTest.extend<{ mini: Second }>({
  seeded: {
    profile: 'small',
    options: {
      edit: `
    update agent set state='closed', closed_generation=generation, close_outcome='{"ended":[],"alive":[],"unverifiable":[]}' where role<>'manager' and not (closed_generation is generation and close_outcome is not null);
    ${stopManagers}
    insert into machine(id,created_at,updated_at,name,state) select '${ID}',created_at,updated_at,'mini','active' from machine where local=1;
    insert into machine_harness(machine_id,harness,created_at,updated_at,path,version,models,seen_at)
      select '${ID}',harness,created_at,updated_at,path,version,models,seen_at from machine_harness where machine_id=(select id from machine where local=1);`,
    },
  },
  mini: async ({ keep, d }, use) => {
    await use(await keep(async () => new Second(d), m => m.end()))
  },
})

test('machine_states: added, connected, refused beside connected', async ({ context, page, d, mini }) => {
  const pages = await open(context, page, d, `/machines/${ID}`)
  // Added: not connected yet, and when; the two settings are copied together. No trouble.
  await each(pages, card, { en: /not connected yet · Added /, 'zh-CN': /还没连上 · 添加于 /, ja: /まだ接続されていません · 追加日時 / })
  await each(pages, footer, { en: '2 not connected yet', 'zh-CN': '2 台还没连上', ja: '2 台がまだ接続されていません' })
  await each(pages, p => card(p).locator('[data-load]'), { en: 'The machine has not connected yet.', 'zh-CN': '机器还没连上。', ja: 'マシンはまだ接続されていません。' })
  const { socket } = await d.api.get<Machines & { socket: string }>('/api/machines')
  for (const p of pages) {
    await card(p).locator('[aria-haspopup]').first().click()
    const copy = p.getByRole('dialog').getByRole('button').first()
    await copy.click()
    expect(await p.evaluate(() => (window as unknown as { copied: string[] }).copied)).toEqual([JSON.stringify({ machine_id: ID, socket })])
    await p.keyboard.press('Escape')
  }

  await mini.connect()
  await each(pages, card, { en: /Machine service .+ · connected/, 'zh-CN': /机器服务 .+ · 已连接/, ja: /マシンサービス .+ · 接続中/ })
  await each(pages, footer, { en: '1 not connected yet', 'zh-CN': '1 台还没连上', ja: '1 台がまだ接続されていません' })
  for (const p of pages) {
    await expect(card(p).locator('[data-harness]')).toHaveCount((await mini.row()).harnesses.length)
    await expect(card(p).locator('[data-files]')).toBeVisible()
  }

  // Another start joins under the same id: refused, said beside "connected", which stays.
  const other = new Second(d, 'other')
  other.start()
  try {
    await each(pages, card, { en: /Last connection refused at .+ · this machine is connected from another start/, 'zh-CN': /上次连接被拒于 .+ · 这台机器已有另一次启动连着/, ja: /接続の最終拒否日時 / })
  } finally {
    await endChild(other.child)
  }
  await each(pages, card, { en: '· connected', 'zh-CN': '· 已连接', ja: '· 接続中' })
  await none(pages, p => p.locator('[data-trouble].text-hold'))
})

test('machine_states: cut off with work waiting, told after two minutes, back, removed', async ({ context, page, d, mini }) => {
  const harbor = await project(d, 'harbor')
  const say = async (intent: string, text: string) => {
    const r = await d.api.post<{ message: { id: string } }>('/api/chat/post', { place: `intent:${intent}`, text })
    expect(r.status).toBe(200)
    return r.body.message.id
  }
  const draft = async (title: string) => {
    const r = await d.api.post<{ intent: IntentLine }>(`/api/projects/${harbor.id}/intents`, { title, goal: 'to be done there' })
    expect(r.status, JSON.stringify(r.body)).toBe(200)
    return r.body.intent
  }
  const delegate = async (i: IntentLine) => expect((await d.api.post(`/api/intents/${i.id}/delegate`, { machine: ID })).status).toBe(200)
  const team = async (i: IntentLine) => (await d.api.get<{ items: Agent[] }>(`/api/agents?project=${harbor.id}&intent=${i.id}&state=live`)).items

  // One intent runs on the machine; another is handed over and not taken when it goes.
  await mini.connect()
  const [runs, waits] = [await draft('runs there'), await draft('starts there')]
  await delegate(runs)
  await expect.poll(async () => (await team(runs)).map(a => a.state)).toEqual(['idle'])
  const lead = (await team(runs))[0]!

  const at = (i: IntentLine) => `${d.origin}/p/${harbor.id}/i/${i.id}`
  const pages = await open(context, page, d, `/p/${harbor.id}/i/${runs.id}`)
  const [en, zh] = pages as [Page, Page, Page]
  const clock = new Clock(d, pages)
  await clock.pass(0)
  await none(pages, p => p.locator('[data-cut-off]'))
  mini.child!.kill('SIGSTOP')
  await delegate(waits)
  await mini.cut()
  const cut = clock.at
  const time = (lang: Lang) => new Intl.DateTimeFormat(lang, { timeStyle: 'short' }).format(cut)
  const since: Words = { en: `cut off since ${time('en')}`, 'zh-CN': `从 ${time('zh-CN')} 起断线`, ja: `${time('ja')} から切断中` }

  // Said at once, wherever the machine is: the footer, the intent's row, the title line.
  await each(pages, footer, { en: '1 cut off', 'zh-CN': '1 台断线', ja: '1 台が切断中' })
  for (const p of pages) {
    // Whole, on the footer's one line.
    expect(await footer(p).evaluate(el => ({ cut: el.scrollWidth > el.clientWidth, lines: Math.round(el.getBoundingClientRect().height / parseFloat(getComputedStyle(el).lineHeight)) }))).toEqual({ cut: false, lines: 1 })
  }
  await each(pages, p => p.locator('main [data-cut-off]'), since)
  for (const p of pages) {
    await orange(p.locator('main [data-cut-off]'), 'text-hold-ink')
    const machine = p.locator(`[data-level="two"] [data-intent="i${waits.no}"] [data-machine]`)
    await expect(machine).toContainText('mini')
    await orange(machine, 'text-hold')
  }

  await each(pages, p => p.locator(`[data-level="two"] [data-intent="i${runs.no}"]`), { ...since, en: `Cut off since ${time('en')}` })

  // A message sent now is not delivered, and says why.
  const sent = await say(runs.id, 'say hi, then reply')
  const word = (p: Page) => p.locator(`[data-message="${sent}"] [data-state]`)
  await each(pages, word, { en: 'not delivered · mini cut off', 'zh-CN': '未送达 · mini 断线', ja: 'mini が切断中' })

  // Its agent: the last state known, and the cut.
  await goto(pages, `${at(runs)}?view=agents`)
  const line = (p: Page) => p.locator(`[data-live] [data-agent="${lead.id}"]`)
  await each(pages, line, { en: `machine cut off since ${time('en')}`, 'zh-CN': `机器从 ${time('zh-CN')} 起断线`, ja: `マシンが ${time('ja')} から切断中` })
  await each(pages, line, { en: 'not heard from since', 'zh-CN': '起没有消息', ja: '応答がありません' })

  // The intent handed over waits for it.
  await goto(pages, at(waits))
  await each(pages, p => p.locator('[data-waits-for]'), {
    en: `Waiting for mini to connect before starting i${waits.no}.`, 'zh-CN': `正等待 mini 连上，再启动 i${waits.no}。`, ja: `mini の接続後に i${waits.no} を起動します。`,
  })

  // The machine's name leads to its card: since when, for how long; nothing is read from it.
  for (const p of pages) await p.locator('main').getByRole('link', { name: 'mini' }).or(p.locator('main').getByRole('button', { name: 'mini' })).first().click()
  await each(pages, card, { en: /cut off since .+ · Cut off for less than a minute/, 'zh-CN': /起断线 · 已断线 不到一分钟/, ja: /から切断中 · 切断から 1分未満/ })
  await each(pages, p => card(p).locator('[data-load]'), { en: 'The machine is cut off.', 'zh-CN': '机器已断线。', ja: 'マシンが切断されています。' })

  // Two minutes less a millisecond: nothing is asked of the user.
  await goto(pages, `${d.origin}/machines/${ID}?right=needs`)
  const row = (p: Page) => p.locator('[data-row="cut_off"]')
  const list = (p: Page) => p.locator('[data-row], [data-fresh]').first()
  for (const p of pages) await expect(list(p)).toBeVisible()
  await clock.pass(TWO_MINUTES - 1)
  await none(pages, row)
  expect((await d.api.get<Needs>('/api/needs')).cut_off).toEqual([])
  // The moment: behind "1 new" in the lists open since before; one tab is in the background.
  await visibility(zh, 'hidden')
  await clock.pass(1)
  await expect(en.locator('[data-fresh]')).toHaveText('1 new')
  await expect(row(en)).toHaveCount(0)
  await expect(zh.locator('[data-fresh]')).toHaveCount(0)
  await visibility(zh, 'visible')
  for (const p of pages) await p.locator('[data-fresh]').click()
  await each(pages, row, { en: '2 agents, including pending starts', 'zh-CN': '2 个 agent，含等待启动的', ja: 'agent 2 件（起動待ちを含む）' })
  await each(pages, row, { en: new RegExp(`cut off since .*${time('en')}`), 'zh-CN': new RegExp(`从 .*${time('zh-CN')} 起断线`), ja: new RegExp(`${time('ja')} から切断中`) })
  await each(pages, p => p.locator('[data-group="cutOff"] h3'), { en: '1 machine cut off', 'zh-CN': '机器断线 1 台', ja: '切断中のマシン 1 台' })

  // The minute comes: the card counts on.
  await clock.minute()
  await each(pages, card, { en: 'Cut off for 2', 'zh-CN': '已断线 2', ja: '切断から 2' })

  // Back: every page follows by itself. The open list keeps the row, settled.
  await mini.connect()
  await each(pages, card, { en: '· connected', 'zh-CN': '· 已连接', ja: '· 接続中' })
  for (const p of pages) {
    await expect(card(p).locator('[data-load-now]')).toBeVisible()
    await expect(card(p).locator('[data-files]')).toBeVisible()
  }
  await each(pages, row, { en: 'no longer waits', 'zh-CN': '已不再等待', ja: 'もう待っていません' })
  await each(pages, footer, { en: '1 not connected yet', 'zh-CN': '1 台还没连上', ja: '1 台がまだ接続されていません' })
  await expect.poll(async () => (await d.api.get<Needs>('/api/needs')).cut_off).toEqual([])
  // The start it had not taken is taken, and the old message arrives.
  await expect.poll(async () => (await team(waits)).map(a => a.state)).toEqual(['idle'])
  await goto(pages, at(runs))
  await each(pages, word, { en: 'took effect', 'zh-CN': '已生效', ja: '反映済み' })
  await none(pages, p => p.locator('[data-cut-off]'))

  // Removed: its card says so, its agents are closed by it, and no footer counts it.
  await mini.cut()
  await each(pages, footer, { en: '1 cut off', 'zh-CN': '1 台断线', ja: '1 台が切断中' })
  await clock.pass(TWO_MINUTES)
  await expect.poll(async () => (await d.api.get<Needs>('/api/needs')).cut_off.length).toBe(1)
  expect((await d.api.post(`/api/machines/${ID}/remove`, {})).status).toBe(200)
  await each(pages, footer, { en: '1 not connected yet', 'zh-CN': '1 台还没连上', ja: '1 台がまだ接続されていません' })
  expect((await d.api.get<Needs>('/api/needs')).cut_off).toEqual([])
  await goto(pages, `${d.origin}/machines/${ID}?right=needs`)
  await each(pages, card, { en: 'This machine was removed.', 'zh-CN': '这台机器已移除。', ja: 'このマシンは削除されました。' })
  await none(pages, row)
})

test('machine_states: a closed teamlead says its machine is cut off, beside what closed it', async ({ context, page, d, mini }) => {
  const harbor = await project(d, 'harbor')
  await mini.connect()
  const made = await d.api.post<{ intent: IntentLine }>(`/api/projects/${harbor.id}/intents`, { title: 'closed there', goal: 'to be done there' })
  const path = `/api/intents/${made.body.intent.id}`
  expect((await d.api.post(`${path}/delegate`, { machine: ID })).status).toBe(200)
  const agents = async (state: string) => (await d.api.get<{ items: Agent[] }>(`/api/agents?project=${harbor.id}&intent=${made.body.intent.id}&state=${state}`)).items
  await expect.poll(async () => (await agents('live')).map(a => a.state)).toEqual(['idle'])
  const lead = (await agents('live'))[0]!
  expect((await d.api.post(`/api/agents/${lead.id}/close`, { generation: lead.generation })).status).toBe(200)
  await expect.poll(async () => (await agents('closed')).map(a => a.state)).toEqual(['closed'])

  const pages = await open(context, page, d, `/p/${harbor.id}/i/${made.body.intent.id}?view=agents`)
  const clock = new Clock(d, pages)
  await clock.pass(0)
  const fold = (p: Page) => p.locator('[data-closed-fold]')
  const line = (p: Page) => p.locator(`[data-closed] [data-agent="${lead.id}"]`)
  const closed: Words = { en: 'closed by you', 'zh-CN': '你关闭的', ja: 'あなたが終了' }
  const cutWords = (): Words => {
    const time = (lang: Lang) => new Intl.DateTimeFormat(lang, { timeStyle: 'short' }).format(clock.at)
    return { en: `machine cut off since ${time('en')}`, 'zh-CN': `机器从 ${time('zh-CN')} 起断线`, ja: `マシンが ${time('ja')} から切断中` }
  }
  for (const p of pages) await fold(p).click()
  await each(pages, line, closed)
  const without = await Promise.all(pages.map(p => line(p).innerText()))

  // The open list follows the machine alone: nothing of the agent changes.
  await mini.cut()
  await each(pages, line, cutWords())
  await each(pages, line, closed)
  await mini.connect()
  for (const [i, p] of pages.entries()) await expect.poll(() => line(p).innerText()).toBe(without[i])

  // Folded, cut, a start asked for, opened: the row says why it does not start.
  for (const p of pages) await fold(p).click()
  await mini.cut()
  const words = cutWords()
  await clock.pass(TWO_MINUTES)
  expect((await d.api.get<Needs>('/api/needs')).cut_off).toEqual([])
  expect((await d.api.post(`${path}/start-again`, {})).status).toBe(200)
  expect((await d.api.get<Needs>('/api/needs')).cut_off.map(c => c.agents)).toEqual([1])
  for (const p of pages) await fold(p).click()
  await each(pages, line, words)
  await each(pages, line, closed)
  // A message to it is held back by what closed it, not by the cut.
  const sent = await d.api.post<{ message: { id: string } }>('/api/chat/post', { place: `intent:${made.body.intent.id}`, text: 'say hi, then reply' })
  expect(sent.status).toBe(200)
  const m = await d.api.get<{ message: { delivery: { word: string; beside: unknown } } }>(`/api/messages/${sent.body.message.id}`)
  expect(m.message.delivery).toMatchObject({ word: 'not_delivered', beside: { kind: 'agent', state: 'closed' } })

  // Back: the start is taken; it is a live agent, on a machine that is there.
  await mini.connect()
  await expect.poll(async () => (await agents('live')).map(a => a.state)).toEqual(['idle'])
  await each(pages, p => p.locator(`[data-live] [data-agent="${lead.id}"]`), { en: 'teamlead', 'zh-CN': 'teamlead', ja: 'teamlead' })
  await none(pages, p => p.locator(`[data-agents] [data-agent="${lead.id}"] .text-hold-ink`))
  expect((await d.api.get<Needs>('/api/needs')).cut_off).toEqual([])
})
