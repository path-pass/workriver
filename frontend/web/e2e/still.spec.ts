// The rule (page.md 10): nothing the user can press changes its place unless the user acts, and
// what is pressed is what is done. For every place that keeps it: the boxes of its controls
// before and after a change of data, without any input; and a control pressed while the data
// under it changes, each kind of outcome judged by its own sign, since a refusal by the page and
// a click that was lost both send nothing. A new place is a new row of a table here.
import { basename } from 'node:path'
import type { Locator, Page } from '@playwright/test'
import { codeLine } from './code'
import type { Agent } from '../src/next/api/wire'
import { project, signIn, type Daemon, type Forward } from './daemon'
import { enter, expect, fixedTest as test, idleTeamlead, rewrite, settled, test as live, workersStopped } from './fixtures'
import { aim, moved, places } from './still'
import { harness, machinesScene, process, refusal, type Card } from './still-machines'
import { agentsScene, held, idle, order, waiting, working, type Row } from './still-agents'

const LANGS = ['en', 'zh-CN', 'ja'] as const
const speak = (page: Page, lang: string) => page.addInitScript(l => localStorage.setItem('workriver.lang', l), lang)
/** The page's width, and how its work is brought up there: narrow, the conversation is shown first. */
const WIDTHS = [[1440, async () => {}], [700, (page: Page) => page.locator('[data-width="narrow"] > nav button').nth(1).click()]] as const
const long = 'the worktree /srv/code/harbor.worktrees/sync-offline could not be made: the branch is checked out in another worktree'
const unreadable = `/proc/718/environ: permission denied while checking processes in /srv/${'harbor/'.repeat(40)}worker`

/** One change of data that touches everything a line says, and which agents there are. */
const BEFORE: Row[] = [
  { name: 'a-lead', role: 'teamlead', ...idle, ...waiting(6) },
  { name: 'b-works', ...working(7) },
  { name: 'c-blocked', state: 'blocked', turn: 7, situation: { row: 'blocked' } },
  { name: 'd-stopped', state: 'stopped', situation: { row: 'stopped' }, start_error: { kind: 'text', text: long }, stopped_on: 'desk-mini' },
  { name: 'e-closing', state: 'closed', situation: { row: 'close_harness_runs' } },
  { name: 'f-idle', ...idle },
  { name: 'g-again', role: 'teamlead', state: 'stopped', start_again: true, situation: { row: 'stopped' } },
  { name: 'h-works', ...working(7) },
].map(r => (r.name === 'e-closing' ? { ...r, state: 'lost' } : r) as Row)
const AFTER: Row[] = [
  { name: 'a-lead', role: 'teamlead', ...working(128), ...held('m1', 360_000, 12), orders: [order('stop', 'not_delivered_ended', { turn: 127, reason: 'turn_ended' })] },
  {
    name: 'b-works', state: 'closed', closed_generation: 1, situation: { row: 'closed', by: { kind: 'user' } },
    close_outcome: { ended: [], alive: [], unverifiable: [], incomplete: [unreadable, '/proc/719/stat: permission denied'] },
  },
  { name: 'bb-new', ...working(1) },
  { name: 'c-blocked', state: 'blocked', turn: 7, situation: { row: 'blocked' }, ...waiting(1), orders: [order('stop', 'did_not_take_effect', { turn: 6, reason: 'refused' })] },
  { name: 'd-stopped', state: 'stopped', situation: { row: 'stopped' }, start_error: { kind: 'text', text: long }, stopped_on: 'desk-mini', cut_off_ms: Date.UTC(2026, 0, 1) },
  { name: 'e-closing', state: 'lost', situation: { row: 'close_harness_runs' }, file_refusal: 'older', leftovers: 2 },
  { name: 'f-idle', ...idle, unusable_reason: 'quota', unusable_since_ms: Date.UTC(2026, 0, 1), file_refusal: 'older' },
  { name: 'g-again', role: 'teamlead', state: 'starting', generation: 2, situation: { row: 'starting' } },
]

for (const lang of LANGS)
  for (const [width, toWork] of WIDTHS)
    test(`the agents list keeps every control in its place, every line one height (${lang}, ${width} px)`, async ({ page, d }) => {
      await speak(page, lang)
      await page.setViewportSize({ width, height: 1000 })
      const s = await agentsScene(page, d)
      await s.open(BEFORE, toWork)
      const before = await places(s.list)
      const height = (l: Locator) => l.evaluateAll(ls => [...new Set(ls.map(e => e.getBoundingClientRect().height))])
      await expect.poll(() => height(s.list.locator('li'))).toHaveLength(1)
      await s.draw(AFTER)
      await expect(s.line('b-works').locator('[data-fact]').filter({ hasText: unreadable })).toBeVisible()
      await expect.poll(() => moved(s.list, before)).toEqual([])
      await expect.poll(() => height(s.list.locator('li'))).toHaveLength(1)
      // The short words of a line are whole, side by side with the count of what waits.
      const cut = () => s.list.locator('[data-outcome], [data-stuck], [data-act="waiting"], [data-more]').evaluateAll(es => es.filter(e => e.scrollWidth > e.clientWidth || e.parentElement!.scrollWidth > e.parentElement!.clientWidth + 1).map(e => e.textContent))
      await expect(s.line('a-lead').locator('[data-outcome="turn_ended"]')).toBeVisible()
      await expect(s.line('a-lead').locator('[data-stuck]')).toBeVisible()
      await expect.poll(cut).toEqual([])
      const more = s.line('e-closing').locator('[data-more]')
      await expect(more).toHaveText({ en: '1 more', 'zh-CN': '还有 1 条', ja: '他 1 件' }[lang])
      await more.hover()
      await expect(page.getByRole('tooltip')).toHaveText({
        en: '2 processes of its previous run are still running',
        'zh-CN': '上次运行的 2 个进程仍在运行',
        ja: '前回の実行の 2 個のプロセスがまだ動いています',
      }[lang])
      await page.unrouteAll({ behavior: 'ignoreErrors' })
    })

/**
 * Whether the letter at `at` of `e`'s one text is drawn, or the one at the line's end: whether its
 * pixels are those it has when nothing of the line is cut. WebKit gives no box of a letter it cut.
 */
async function drawn(page: Page, e: Locator, at?: number): Promise<boolean> {
  const overflow = (to: string) => e.evaluate((e, to) => void (e.style.overflow = to), to)
  await overflow('visible')
  const clip = await e.evaluate((e, at) => {
    const box = (k: number) => {
      const r = document.createRange()
      r.setStart(e.firstChild!, k)
      r.setEnd(e.firstChild!, k + 1)
      return r.getBoundingClientRect()
    }
    const end = e.getBoundingClientRect().right
    const { top, bottom, left, right } = box(at ?? [...e.textContent!].findIndex((c, k) => c !== ' ' && box(k).right > end))
    const [x, y] = [Math.ceil(left), Math.ceil(top)]
    return { x, y, width: Math.floor(right) - x, height: Math.floor(bottom) - y }
  }, at)
  const shot = async () => (await page.screenshot({ clip })).toString('base64')
  const whole = await shot()
  await overflow('')
  const cut = await shot()
  return page.evaluate(async shots => {
    const [a, b] = await Promise.all(shots.map(async png => {
      const i = new Image()
      i.src = `data:image/png;base64,${png}`
      await i.decode()
      const c = Object.assign(document.createElement('canvas'), { width: i.width, height: i.height }).getContext('2d')!
      c.drawImage(i, 0, 0)
      return [...c.getImageData(0, 0, i.width, i.height).data]
    }))
    // The same letter drawn twice may differ by a step of its grey.
    return a!.every((v, k) => Math.abs(v - b![k]!) < 8)
  }, [cut, whole])
}

const RUNS = {
  en: ['· background command running: “', /· (\d+) background commands running, first: “/],
  'zh-CN': ['· 后台命令运行中：“', /· (\d+) 个后台命令运行中，第一个：“/],
  ja: ['· バックグラウンドコマンド実行中：「', /· (\d+) 件のバックグラウンドコマンド実行中、最初：「/],
} as const

for (const lang of LANGS)
  for (const [width, toWork] of [...WIDTHS, [960, wideRight]] as const)
    test(`what an idle agent runs in the background comes, changes, grows long and goes (${lang}, ${width} px): nothing moves, and a number of two digits is drawn whole`, async ({ page, d }) => {
      await speak(page, lang)
      await page.setViewportSize({ width, height: 1000 })
      const s = await agentsScene(page, d)
      // A dated time, and more facts beside it: the least room its words have.
      const me = (background?: Agent['background']): Row[] => [
        { name: ME, id: s.real, ...idle, blind: 'task', leftovers: 2, orders: [order('stop', 'took_effect', { turn: 6 })], background },
        { name: 'z-below', ...idle },
      ]
      await s.open(me(), toWork, `&agent=${s.real}`)
      const line = s.line(ME)
      const says = line.locator('[data-says]')
      const block = page.locator('[data-state-block]')
      await expect(line.locator('[data-more]')).toBeVisible()
      const heights = () => Promise.all([line, says, block].map(async l => (await l.isVisible()) && (await l.boundingBox())!.height))
      const [list, output, tall] = [await places(s.list), await places(block), await heights()]
      const still = async () => {
        await expect.poll(() => moved(s.list, list)).toEqual([])
        await expect.poll(() => moved(block, output)).toEqual([])
        await expect.poll(heights).toEqual(tall)
      }
      const digit = await says.evaluate(e => {
        const c = document.createElement('canvas').getContext('2d')!
        c.font = getComputedStyle(e).font
        return [...'812345679'].reduce((a, b) => (c.measureText(b).width > c.measureText(a).width ? b : a))
      })
      await s.draw(me({ text: 'Wait five seconds', count: 1 }))
      await expect(says).toContainText(RUNS[lang][0])
      await still()
      await s.draw(me({ text: `Build the page ${'and its parts '.repeat(13)}…`, count: Number(digit + digit) }))
      await expect(says).toContainText(RUNS[lang][1])
      await still()
      // once: the words asserted above, to find the number's last digit in them.
      const text = (await says.textContent())!
      const last = text.match(RUNS[lang][1])!.index! + 3
      expect(text[last]).toBe(digit)
      await expect.poll(() => drawn(page, says, last), `the last digit of ${digit + digit}`).toBe(true)
      await expect.poll(() => drawn(page, says), 'the letter at the end of the line that is cut').toBe(false)
      await s.draw(me())
      await expect(says).not.toContainText('·')
      await still()
      await page.unrouteAll({ behavior: 'ignoreErrors' })
    })

test('a command in a script read from the right stays between its marks, before the fact behind it', async ({ page, d }) => {
  await page.setViewportSize({ width: 1440, height: 1000 })
  const s = await agentsScene(page, d)
  const name = '\u05d1\u05e0\u05d9\u05d9\u05d4'
  await s.open([{ name: ME, id: s.real, ...idle, leftovers: 2, background: { text: name, count: 3 } }], undefined, `&agent=${s.real}`)
  const facts = page.locator('[data-state-block] [data-facts]')
  await expect(facts).toContainText(name)
  // Places from left to right say the order on one line only, and the font decides where a line breaks.
  await facts.evaluate(e => { e.style.whiteSpace = 'nowrap' })
  const place = (what: string) => facts.evaluate((e, what) => {
    const walk = document.createTreeWalker(e, NodeFilter.SHOW_TEXT)
    for (let n = walk.nextNode(); n; n = walk.nextNode()) {
      const at = n.textContent!.indexOf(what)
      if (at < 0) continue
      const r = document.createRange()
      r.setStart(n, at)
      r.setEnd(n, at + 1)
      const box = r.getBoundingClientRect()
      return { left: box.x, middle: box.y + box.height / 2 }
    }
    throw new Error(`no ${what}`)
  }, what)
  // once: the places at one instant, after the words came.
  const places = [await place('“'), await place(name.at(-1)!), await place('”'), await place('2 processes')]
  const middles = places.map(p => p.middle)
  // Letters of two fonts on a line differ by less than half of its 16 px.
  expect(Math.max(...middles) - Math.min(...middles), 'all four stand on one line').toBeLessThan(8)
  const lefts = places.map(p => p.left)
  expect(lefts).toEqual(lefts.toSorted((a, b) => a - b))
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('the test of the rule turns red on a control replaced in its box, and on a list the product scrolls by some pixels', async ({ page, d }) => {
  const s = await agentsScene(page, d)
  await page.setViewportSize({ width: 1440, height: 500 })
  await s.open(BEFORE)
  const before = await places(s.list)
  await expect.poll(() => moved(s.list, before)).toEqual([])
  await s.act('b-works', 'close').evaluate(e => e.replaceWith(e.cloneNode(true)))
  await expect.poll(() => moved(s.list, before)).toEqual([expect.stringContaining('stands where')])
  await s.open(BEFORE)
  const again = await places(s.list)
  await s.list.evaluate(e => { e.scrollTop = 7 })
  await expect.poll(() => moved(s.list, again)).toContainEqual(expect.stringContaining('was scrolled from 0 to 7'))
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

// ---- A press while the data changes ------------------------------------------------------------

type Scene = Awaited<ReturnType<typeof agentsScene>>
interface Did { page: Page; s: Scene }
/** A control of a line: the line as it offers it, another start or turn that offers it too, and one that does not. */
interface Place {
  control: (s: Scene) => Locator
  offers: Partial<Row>
  another: Partial<Row>
  not: Partial<Row>
  /** That the act was done once, on the line as `on` says it. */
  did: (x: Did, on: 'offers' | 'another') => Promise<void>
  /** When the line changed to `not` during the press: `did` on what was pressed, unless said here. */
  stale?: (x: Did) => Promise<void>
}
const ME = 'b-me'
const act = (name: string) => (s: Scene) => s.act(ME, name)
const opened = async ({ page, s }: Did) => {
  await expect(page).toHaveURL(new RegExp(`agent=${s.id(ME)}`))
  await expect(page.locator(`[data-output="${s.id(ME)}"]`)).toBeVisible()
  // once: opening an output writes nothing.
  expect(s.posts).toEqual([])
}
const said = async ({ page, s }: Did, outcome: string) => {
  await expect(s.line(ME).locator(`[data-outcome="${outcome}"]`)).toBeVisible()
  await expect(page.locator('[data-announce]')).toContainText(ME)
}
const START = { offers: 1, another: 2 } as const

const PLACES: Record<string, Place> = {
  'stop turn': {
    control: act('stop'), offers: { ...working(7) }, another: { ...working(8) }, not: { ...idle, turn: 8 },
    did: async (x, on) => {
      await expect.poll(() => x.s.posts).toEqual([{ url: `/api/agents/${x.s.id(ME)}/stop`, body: { generation: 1, turn: on === 'offers' ? 7 : 8 } }])
      // The service does not know the made-up agent: its refusal is said on the line.
      await said(x, 'not_done')
    },
  },
  close: {
    control: act('close'), offers: { ...idle }, another: { ...idle, generation: 2 }, not: { state: 'closed', generation: 2, situation: { row: 'closed', by: { kind: 'user' } } },
    did: async ({ page, s }, on) => {
      const dialog = page.getByRole('dialog', { name: `Close ${ME}` })
      await expect(dialog).toBeVisible()
      // once: nothing is sent before it is confirmed.
      expect(s.posts).toEqual([])
      // It names the start it was opened on, also when the line has another by now.
      const start = dialog.locator('[data-start]')
      await expect(start).toHaveText(`start ${START[on]}`)
      await s.draw([quiet, { name: ME, role: 'teamlead', ...idle, generation: 9 }])
      await expect(s.line(ME).locator('[data-start]').first()).toHaveText('start 9')
      await expect(start).toHaveText(`start ${START[on]}`)
      await dialog.getByRole('button', { name: 'Close it' }).click()
      await expect.poll(() => s.posts).toEqual([{ url: `/api/agents/${s.id(ME)}/close`, body: { generation: START[on] } }])
      await expect(dialog.getByRole('alert')).toBeVisible()
    },
  },
  'start again': {
    control: act('startAgain'), offers: { state: 'stopped', start_again: true, situation: { row: 'stopped' } }, another: { state: 'stopped', start_again: true, generation: 2, situation: { row: 'stopped' } }, not: { ...idle, generation: 2 },
    did: async x => {
      await expect.poll(() => x.s.posts.map(p => p.url)).toEqual([expect.stringMatching(/^\/api\/intents\/[^/]+\/start-again$/)])
      await said(x, 'not_done')
    },
    // The page knows of the newer start: it sends nothing, and says why.
    stale: async x => {
      await said(x, 'not_done')
      await expect(x.s.line(ME).locator('[data-fact]')).toHaveText(/^nothing was sent/)
      // once: the line has said that nothing was sent.
      expect(x.s.posts).toEqual([])
    },
  },
  'end processes': {
    control: act('endProcesses'), offers: { state: 'lost', situation: { row: 'close_harness_runs' } }, another: { state: 'lost', generation: 2, situation: { row: 'close_unanswered' } }, not: { state: 'closed', situation: { row: 'closed', by: { kind: 'user' } } },
    did: opened,
  },
  'N waiting': {
    control: act('waiting'), offers: { ...working(7), ...waiting(3) }, another: { ...working(7), ...waiting(12) }, not: { ...idle, ...waiting(0) },
    did: async x => {
      await opened(x)
      await expect(x.page.locator('[data-waiting-list] [aria-expanded="true"]')).toBeVisible()
    },
  },
}

/** The line, under one that changes its height today with every state, over one more. */
const lead = (more: Partial<Row>): Row => ({ name: 'a-lead', role: 'teamlead', ...more })
const quiet = lead({ ...idle })
const loud = lead({ ...working(9), ...held('m1', 360_000, 12), orders: [order('stop', 'did_not_take_effect', { turn: 8, reason: 'refused' })] })

for (const [name, p] of Object.entries(PLACES))
  test(`${name}, pressed while the data changes: done once, on what was pressed, or not at all`, async ({ page, d }) => {
    test.slow()
    const s = await agentsScene(page, d)
    // What a start would do is the service's; here only what is asked.
    await page.route('**/start-again', r => r.fulfill({ status: 422, json: { kind: 'refused', code: 'made.up', params: {}, message: 'made up' } }))
    const me = (more: Partial<Row>): Row => ({ name: ME, role: 'teamlead', ...more })
    const x = { page, s }
    const control = p.control(s)
    const fresh = async (first: Partial<Row> = p.offers) => {
      s.posts.length = 0
      await s.open([quiet, me(first)])
      await expect(control).toBeVisible()
    }
    /** Nothing came of it: nor by the time the page has read and drawn another change. */
    const nothing = async () => {
      await s.draw([quiet, me(p.not)])
      await expect(page.getByRole('dialog')).toHaveCount(0)
      await expect(page).not.toHaveURL(/agent=/)
      await expect(s.line(ME).locator('[data-outcome]')).toHaveCount(0)
      // once: read after the page drew a later change.
      expect(s.posts).toEqual([])
    }

    await test.step('after the aim: the press takes what the line shows by then', async () => {
      await fresh()
      await aim(page, control)
      await s.draw([loud, me(p.another)])
      await page.mouse.down()
      await page.mouse.up()
      await p.did(x, 'another')
    })
    await test.step('after the aim, no longer offered: its place is empty', async () => {
      await fresh()
      await aim(page, control)
      await s.draw([loud, me(p.not)])
      await expect(control).toHaveCount(0)
      await page.mouse.down()
      await page.mouse.up()
      await nothing()
    })
    for (const by of ['mouse', 'Space'] as const)
      await test.step(`during the press (${by}), no longer offered: the release does it on what was pressed`, async () => {
        await fresh()
        if (by === 'mouse') {
          await aim(page, control)
          await page.mouse.down()
        } else {
          await control.focus()
          await page.keyboard.down('Space')
        }
        await s.draw([loud, me(p.not)])
        await expect(control).toBeVisible()
        await (by === 'mouse' ? page.mouse.up() : page.keyboard.up('Space'))
        await (p.stale ?? (x => p.did(x, 'offers')))(x)
      })
    for (const where of ['on it', 'elsewhere'] as const)
      await test.step(`a second pointer goes down ${where} after the line changed: the first still does what it pressed`, async () => {
        await fresh()
        await aim(page, control)
        await page.mouse.down()
        await s.draw([loud, me(p.another)])
        await (where === 'on it' ? control : page.locator('[data-agents]')).dispatchEvent('pointerdown', { bubbles: true, button: 0, pointerId: 37 })
        await page.mouse.up()
        await (p.stale ?? (x => p.did(x, 'offers')))(x)
      })
    await test.step('Enter takes what the line shows', async () => {
      await fresh()
      await control.focus()
      await s.draw([loud, me(p.another)])
      await page.keyboard.press('Enter')
      await p.did(x, 'another')
    })
    await test.step('an activation with no press before it takes what the line shows', async () => {
      await fresh(p.another)
      await control.evaluate((e: HTMLElement) => e.click())
      await p.did(x, 'another')
    })
    for (const [how, end] of [
      ['the pointer slid off', async () => { await page.mouse.move(5, 5); await page.mouse.up() }],
      ['a cancel', async () => { await control.dispatchEvent('pointercancel', { bubbles: true, pointerId: 1 }); await page.mouse.up() }],
      ['a context menu', async () => { await control.dispatchEvent('contextmenu', { bubbles: true, cancelable: true }); await page.mouse.up() }],
      ['the window losing the focus', async () => { await page.evaluate(() => window.dispatchEvent(new Event('blur'))); await page.mouse.up() }],
    ] as const)
      await test.step(`${how} ends the press: nothing, and the next press has the right target`, async () => {
        await fresh()
        await aim(page, control)
        await page.mouse.down()
        await end()
        await nothing()
        await s.draw([loud, me(p.another)])
        await control.click()
        await p.did(x, 'another')
      })
    await page.unrouteAll({ behavior: 'ignoreErrors' })
  })

test('a stop kept for its focus alone, or whose write is on its way: no key pressed then does anything', async ({ page, d }) => {
  const s = await agentsScene(page, d)
  const stop = s.act(ME, 'stop')
  const me = (more: Partial<Row>): Row => ({ name: ME, ...more })
  await s.open([me(working(7))])
  await stop.focus()
  await s.draw([me(idle)])
  await expect(stop).toBeFocused()
  await page.keyboard.press('Enter')
  await page.keyboard.press('Space')
  await s.draw([me(working(8))])
  // once: read after the page drew a later change.
  expect(s.posts).toEqual([])
  let answer!: () => void
  const gate = new Promise<void>(ok => (answer = ok))
  await page.route('**/stop', async r => {
    await gate
    await r.fulfill({ status: 422, json: { kind: 'refused', code: 'made.up', params: {}, message: 'made up' } })
  })
  await page.keyboard.press('Enter')
  await expect(stop).toHaveAttribute('aria-disabled', 'true')
  await page.keyboard.down('Space')
  answer()
  await expect(s.line(ME).locator('[data-outcome="not_done"]')).toBeVisible()
  await expect(stop).not.toHaveAttribute('aria-disabled', 'true')
  await page.keyboard.up('Space')
  await s.draw([me(working(9))])
  // once: read after the page drew a later change.
  expect(s.posts).toEqual([{ url: `/api/agents/${s.id(ME)}/stop`, body: { generation: 1, turn: 8 } }])
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

for (const [lang, why] of [['en', 'Not available now: what it acts on has changed.'], ['zh-CN', '现在不能用：它针对的内容已经变了。'], ['ja', '今は使えません：対象の状態が変わりました。']] as const)
  test(`a stop kept for its focus alone looks unavailable and says why, on the same button in the same place; Tab and Shift+Tab leave it (${lang})`, async ({ page, d }) => {
    await speak(page, lang)
    const s = await agentsScene(page, d)
    const me = (more: Partial<Row>): Row => ({ name: ME, ...waiting(2), ...more })
    const stop = s.act(ME, 'stop')
    const place = s.line(ME).locator('[data-place="stop"]')
    const hint = page.getByRole('tooltip')
    await s.open([me(working(7))])
    for (const key of ['Tab', 'Shift+Tab']) {
      await s.draw([me(working(7))])
      await stop.focus()
      await expect(hint).toBeVisible()
      await expect(hint).not.toHaveText(why)
      await expect(stop).not.toHaveAttribute('data-unavailable')
      const before = await places(s.list)
      const node = await stop.elementHandle()
      await s.draw([me(idle)])
      await expect(hint).toHaveText(why)
      await expect(stop).toHaveAccessibleDescription(why)
      await expect(stop).toBeFocused()
      await expect(stop).toHaveAttribute('data-unavailable', '')
      await expect(stop).toHaveCSS('text-decoration-line', 'line-through')
      // Not as one whose write is on its way.
      await expect(stop).toHaveCSS('opacity', '1')
      await expect.poll(() => stop.evaluate((e, was) => e === was, node)).toBe(true)
      await expect.poll(() => moved(s.list, before)).toEqual([])
      await page.keyboard.press(key)
      await expect(place).not.toBeFocused()
      await expect(place).toBeHidden()
      await expect(hint.filter({ hasText: why })).toHaveCount(0)
    }
    await page.unrouteAll({ behavior: 'ignoreErrors' })
  })

test("the state block's link to the held message keeps its place and its message while the facts beside it change; the new message comes by redraw", async ({ page, d }) => {
  test.slow()
  const s = await agentsScene(page, d)
  const me = (more: Partial<Row>): Row => ({ name: ME, id: s.real, ...more })
  const A = me({ ...working(7), ...held('message-a', 360_000, 1) })
  const B = me({ ...working(8), ...held('message-b', 60_000, 12), leftovers: 2, file_refusal: 'older', cut_off_ms: Date.UTC(2026, 0, 1), unusable_reason: long, unusable_since_ms: Date.UTC(2026, 0, 1), orders: [order('stop', 'did_not_take_effect', { turn: 7, reason: 'refused' })] })
  const block = page.locator('[data-state-block]')
  const link = block.locator('[data-act="heldLink"]')
  const redraw = block.locator('[data-act="redrawLink"]')
  // Where the made-up messages are, as the link reads it: in the intent's channel.
  const harbor = await project(d, 'harbor')
  const place = { channel: { kind: 'intent', id: harbor.intent(13).id }, root: null }
  await page.route('**/api/messages/message-*', r =>
    r.fulfill({ json: { message: { id: r.request().url().split('/').pop(), project: harbor.id, place, record: null }, records: { tasks: {}, findings: {}, todos: {}, rules: {}, schedules: {}, approvals: {} } } }),
  )
  const fresh = async () => {
    await s.open([A], undefined, `&agent=${s.real}`)
    await expect(link).toBeVisible()
  }
  for (const when of ['before the press', 'during it'])
    await test.step(`another message holds it ${when}: the one shown opens`, async () => {
      await fresh()
      const before = await places(block)
      await aim(page, link)
      if (when === 'during it') await page.mouse.down()
      await s.draw([B])
      await expect(redraw).toBeVisible()
      await expect.poll(() => moved(block, before)).toEqual([])
      if (when === 'before the press') await page.mouse.down()
      await page.mouse.up()
      await expect(page).toHaveURL(/#m-message-a$/)
    })
  await redraw.click()
  await expect(redraw).toHaveCount(0)
  await link.click()
  await expect(page).toHaveURL(/#m-message-b$/)
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('a stop whose turn had ended by itself: named whole beside "may be stuck", said without an open output, and the turn that runs is not shown as stopped', async ({ page, d }) => {
  const s = await agentsScene(page, d)
  const runs = { name: ME, ...working(8), ...held('m1', 360_000, 12) }
  await s.open([runs])
  await s.draw([{ ...runs, orders: [order('stop', 'not_delivered_ended', { turn: 7, reason: 'turn_ended' })] }])
  const l = s.line(ME)
  await expect(l.locator('[data-outcome="turn_ended"]')).toHaveText('turn 7 ended')
  await expect(l.locator('[data-stuck]')).toHaveText('may be stuck')
  await expect(l.locator('[data-says]')).toHaveText('working, turn 8')
  await expect(l.locator('[data-fact]')).toHaveText(/^held at an unconfirmed message/)
  await expect(l.locator('[data-more]')).toHaveCount(0)
  await expect(page.locator('[data-announce]')).toHaveText(`${ME}: your stop of turn 7: not delivered: that turn has ended`)
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

/** The right column dragged to 550 px: at 960 px the output beside the agents is at its narrowest. */
async function wideRight(page: Page) {
  const right = page.locator('aside').last()
  const width = async () => (await right.boundingBox())!.width
  const { x, y } = await aim(page, right.getByRole('separator').first())
  const by = 550 - (await width())
  await page.mouse.down()
  await page.mouse.move(x - by, y, { steps: 4 })
  await page.mouse.up()
  await expect.poll(width).toBe(550)
}

/** Its processes are read, it starts again, they are read again: `again` draws the new start. */
async function startsAgain(page: Page, agent: { id: string; machine: string | null }, open: () => Promise<void>, again: () => Promise<void>) {
  await page.route(`**/api/agents/${agent.id}/processes`, r => r.fulfill({ json: { items: [process(4711), process(4712)].map(p => ({ ...p, machine: agent.machine, agent: agent.id })), complete: true } }))
  await open()
  const output = page.locator(`[data-output="${agent.id}"]`)
  const processes = output.locator('[data-processes]')
  const previous = processes.locator('[data-previous]')
  const end = processes.locator('[data-act="sweep"]')
  const room = () => processes.evaluate(e => { const { x, y, width, height } = e.getBoundingClientRect(); return [x, y, width, height] })
  await expect(processes.locator('li')).toHaveCount(2)
  await expect(end).toBeEnabled()
  await expect(processes.locator('[data-listed]:visible')).toHaveCount(2)
  await settled(page)
  const [before, at] = [await places(output), await room()]
  await again()
  await expect(previous).toBeVisible()
  await expect(previous).toBeInViewport({ ratio: 1 })
  await expect(end).toBeDisabled()
  await expect(processes.locator('[data-listed]:visible'), 'no row says "its run"').toHaveCount(0)
  await expect.poll(() => previous.evaluate(e => e.scrollWidth <= e.clientWidth), 'its words are whole').toBe(true)
  await expect.poll(() => moved(output, before)).toEqual([])
  await expect.poll(room).toEqual(at)
  await processes.locator('[data-read-again]').click()
  await expect(previous).toBeHidden()
  await expect(end).toBeEnabled()
  await expect.poll(room).toEqual(at)
  await page.unrouteAll({ behavior: 'ignoreErrors' })
}

for (const lang of LANGS) {
  for (const [width, toWork] of [...WIDTHS, [1000, async () => {}], [960, wideRight]] as const)
    test(`an agent starts again while its processes are shown (${lang}, ${width} px): they are said to be of the start before, and nothing moves`, async ({ page, d }) => {
      await speak(page, lang)
      await page.setViewportSize({ width, height: 1000 })
      const s = await agentsScene(page, d)
      const me = (generation: number): Row => ({ name: ME, id: s.real, ...idle, generation })
      await startsAgain(page, { id: s.real, machine: s.machine }, () => s.open([me(1)], toWork, `&agent=${s.real}`), () => s.draw([me(2)]))
    })

  test(`the manager starts again while its processes are shown (${lang}, 375 px): they are said to be of the start before, and nothing moves`, async ({ page, d }) => {
    await speak(page, lang)
    await page.setViewportSize({ width: 375, height: 1000 })
    const harbor = await project(d, 'harbor')
    const { manager } = await d.api.get<{ manager: Agent }>(`/api/projects/${harbor.id}`)
    let more = 0
    await page.route(`**/api/projects/${harbor.id}`, r => rewrite(r, body => void (body.manager.generation += more)))
    await signIn(page, d)
    const start = page.locator('[data-manager] [data-start]')
    await startsAgain(page, manager, async () => {
      await page.goto(`${d.origin}/p/${harbor.id}?view=manager`)
      await WIDTHS[1][1](page)
    }, async () => {
      const was = await start.textContent()
      more = 1
      // Any edit of the project makes the page read its manager again.
      expect((await d.api.post(`/api/projects/${harbor.id}/edit`, { title: 'harbor again' })).status).toBe(200)
      await expect(start).not.toHaveText(was!)
    })
  })
}

test('an agent that starts, and one that closes, move nothing: "list changed" stands in its own place, and the user brings them in', async ({ page, d }) => {
  const s = await agentsScene(page, d)
  const rows = (...names: string[]): Row[] => names.map(name => ({ name, ...idle }))
  const drawn = () => page.locator('[data-live] [data-pick]').allTextContents()
  await s.open(rows('b', 'c'))
  const before = await places(s.list)
  await s.draw([...rows('a', 'b'), { name: 'c', state: 'closed', situation: { row: 'closed', by: { kind: 'user' } } }])
  const redraw = page.locator('[data-act="redraw"]')
  await expect(redraw).toHaveText('list changed (2): redraw')
  await expect(s.line('c').locator('[data-says]')).toHaveText('closed by you')
  await expect.poll(() => moved(s.list, before)).toEqual([])
  await expect.poll(drawn).toEqual(['b', 'c', 'zz-witness'])
  await redraw.click()
  await expect.poll(drawn).toEqual(['a', 'b', 'zz-witness'])
  await expect(redraw).toHaveCount(0)
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

// ---- The machine cards ---------------------------------------------------------------------------

const FAR: Card = { name: 'far' }
const CARDS: Card[] = [FAR, { name: 'gone-soon' }, { name: 'never', connected: false, ever_connected: false, heard_at_ms: Date.UTC(2026, 0, 1) }]
const CARDS_AFTER: Card[] = [
  {
    ...FAR, version: '1.1', ssh: 'always-on', connection_refused: refusal(Date.UTC(2026, 0, 2), long), command_refused: refusal(Date.UTC(2026, 0, 3), long),
    harnesses: [harness('claude', { check_result: 'failed', check_summary: long, quota_seen_at_ms: Date.UTC(2026, 0, 1) }), harness('codex')],
    sign_in: [{ harness: 'claude', since_ms: Date.UTC(2026, 0, 1), agents: 2 }, { harness: 'other', since_ms: Date.UTC(2026, 0, 1), agents: 1 }],
  },
  { name: 'gone-soon', state: 'removed' },
  { name: 'new-one' },
  { name: 'never', connected: false, heard_at_ms: Date.UTC(2026, 0, 1), command_refused: refusal(Date.UTC(2026, 0, 3), long) },
]
for (const lang of LANGS)
  for (const width of [1440, 1000])
    test(`the machine cards keep every control in its place, every head one height (${lang}, ${width} px)`, async ({ page, d }) => {
      await speak(page, lang)
      await page.setViewportSize({ width, height: 1000 })
      const s = await machinesScene(page, d)
      s.answers([process(1), process(2)])
      await s.open(CARDS)
      await expect(s.far.locator('[data-pid="1"]')).toBeVisible()
      await expect(s.far.locator('[data-load-now]')).toBeVisible()
      const heads = () => s.all.locator('[data-machine-head]').evaluateAll(hs => [...new Set(hs.map(e => e.getBoundingClientRect().height))])
      await expect.poll(heads).toHaveLength(1)
      const before = await places(s.all)
      // Its machine is cut and back: the answer that comes by itself is another.
      s.answers('cut')
      await s.draw(CARDS_AFTER.map(c => (c.name === 'far' ? { ...c, connected: false, heard_at_ms: Date.UTC(2026, 0, 1) } : c)))
      await expect(s.far.locator('[data-machine-processes] [data-failed]')).not.toBeEmpty()
      await expect.poll(() => moved(s.all, before)).toEqual([])
      s.answers([process(2, { command: long }), process(3)], 9)
      await s.draw(CARDS_AFTER)
      await expect(s.far.locator('[data-pid="1"] [data-gone]')).toBeVisible()
      await expect(s.far.locator('[data-disk]')).toHaveCount(9)
      // Its name, its menu, and now the command that upgrades it.
      await expect(s.far.locator('[data-machine-head] button')).toHaveCount(3)
      await expect.poll(() => moved(s.all, before)).toEqual([])
      await expect.poll(heads).toHaveLength(1)
      await expect(page.locator('[data-announce]')).toContainText('far')
      await page.unrouteAll({ behavior: 'ignoreErrors' })
    })

test("a menu open on a card, and its Remove pressed while everything about the machines changes: that machine's", async ({ page, d }) => {
  const s = await machinesScene(page, d)
  s.answers([process(1)])
  await s.open(CARDS)
  await s.card('gone-soon').getByRole('button', { name: /^Settings of / }).click()
  const remove = page.getByRole('button', { name: 'Remove', exact: true })
  await aim(page, remove)
  s.answers([process(1), process(2)], 9)
  await page.mouse.down()
  await s.draw(CARDS_AFTER)
  await page.mouse.up()
  await expect(page.getByRole('dialog', { name: 'Remove gone-soon' })).toBeVisible()
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('the processes at a reconnection: found again, gone, a pid used again, new; a selection holds only for what is confirmed', async ({ page, d }) => {
  const s = await machinesScene(page, d)
  const list = s.far.locator('[data-machine-processes]')
  const box = (pid: number) => list.getByLabel(`Pick process ${pid}`)
  const end = list.locator('[data-act="sweep"]')
  s.answers([process(1), process(2), process(3)])
  await s.open(CARDS)
  await list.locator('[data-act="pickAll"]').click()
  await expect(end).toHaveText('End these 3')
  s.answers('cut')
  await s.draw([{ ...FAR, connected: false }, ...CARDS.slice(1)])
  await expect(list.locator('[data-failed]')).not.toBeEmpty()
  await expect(end).toHaveAttribute('aria-disabled', 'true')
  await expect(box(1)).toBeChecked()
  await expect(box(1)).toBeDisabled()
  // Back: 1 is found again, 2 is gone, 3 is another process's now, 4 is new.
  s.answers([process(1), process(3, { start: 1_700_000_000_000_001 }), process(4)])
  const release = s.holds()
  await s.draw(CARDS)
  await expect(end).toHaveAttribute('aria-disabled', 'true')
  release()
  await expect(end).toHaveText('End this one')
  await expect(end).not.toHaveAttribute('aria-disabled', 'true')
  await expect(box(1)).toBeChecked()
  for (const pid of [2, 3]) {
    await expect(list.locator(`li[data-pid="${pid}"] [data-gone]`)).toBeVisible()
    await expect(box(pid)).not.toBeChecked()
    await expect(box(pid)).toBeDisabled()
  }
  await expect(list.locator('[data-pid="4"]')).toHaveCount(0)
  // 2 and the old 3 would go, the new 3 and 4 come.
  const redraw = list.locator('[data-act="redraw"]')
  await expect(redraw).toHaveText('list changed (4): redraw')
  await end.click()
  const dialog = page.getByRole('dialog')
  await expect(dialog.locator('li')).toHaveCount(1)
  await expect(dialog.locator('li')).toHaveAttribute('data-pid', '1')
  await page.keyboard.press('Escape')
  await expect(dialog).toHaveCount(0)
  await redraw.click()
  await expect(list.locator('[data-pid="4"]')).toBeVisible()
  await expect(list.locator('[data-gone]')).toHaveCount(0)
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('an open "end" follows the latest reading: nothing is sent for a process it does not confirm', async ({ page, d }) => {
  const s = await machinesScene(page, d)
  const list = s.far.locator('[data-machine-processes]')
  const dialog = page.getByRole('dialog')
  const submit = dialog.locator('button[type="submit"]')
  s.answers([process(1), process(2)])
  await s.open(CARDS)
  await list.locator('[data-act="pickAll"]').click()
  await list.locator('[data-act="sweep"]').click()
  await expect(submit).toBeEnabled()
  s.answers('cut')
  await s.draw([{ ...FAR, connected: false }, ...CARDS.slice(1)])
  await expect(submit).toBeDisabled()
  await expect(dialog.locator('[data-invalid]')).toBeVisible()
  s.answers([process(1), process(2, { start: 1_700_000_000_000_001 })])
  const release = s.holds()
  await s.draw(CARDS)
  await expect(submit).toBeDisabled()
  release()
  await expect(list.locator('li[data-pid="2"] [data-gone]')).toHaveCount(1)
  await expect(submit).toBeDisabled()
  await expect(dialog.locator('li')).toHaveCount(2)
  // once: the button that sends is disabled.
  expect(s.posts).toEqual([])
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('the open card of a machine removed elsewhere, its harnesses changed too: nothing in it moves', async ({ page, d }) => {
  const s = await machinesScene(page, d)
  s.answers([process(1)])
  await page.setViewportSize({ width: 1440, height: 1000 })
  await s.open(CARDS)
  await expect(s.far.locator('[data-load-now]')).toBeVisible()
  await expect(s.far.locator('[data-pid="1"]')).toBeVisible()
  const before = await places(s.all)
  await s.draw([{ ...FAR, state: 'removed', harnesses: [harness('codex')] }, ...CARDS.slice(1)])
  await expect(s.far.locator('[data-act="redraw"]')).toHaveText('list changed (1): redraw')
  await expect(s.far.locator('[data-harness]')).toHaveCount(2)
  await expect.poll(() => moved(s.all, before)).toEqual([])
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('a process pressed at the foot of the scrolled card while a shorter answer comes: it stays under the pointer, and is the one picked', async ({ page, d }) => {
  const s = await machinesScene(page, d)
  const all = [1, 2, 3, 4, 5, 6].map(pid => process(pid))
  const at = s.id('far')
  await page.setViewportSize({ width: 1440, height: 1000 })
  s.answers(all, 1, {
    sweeps: [{ id: 's1', machine: at, processes: [7, 8, 9].map(pid => ({ ...process(pid), machine: at })), progress: 'accepted', report: null, word: 'in_progress' }],
    files: [{ agent: 'a1', size: 1 }, { agent: 'a2', size: 1 }],
  })
  await s.open(CARDS)
  const card = page.locator(`[data-card="${at}"]`)
  const box = card.getByLabel('Pick process 6')
  await expect(card.locator('[data-sweep="s1"]')).toBeVisible()
  await expect(card.locator('[data-load-now]')).toBeVisible()
  await card.hover()
  await page.mouse.wheel(0, 5000)
  await expect.poll(() => card.evaluate(e => e.scrollHeight - e.clientHeight - e.scrollTop)).toBeLessThan(1)
  await expect.poll(() => card.evaluate(e => e.scrollTop)).toBeGreaterThan(50)
  await aim(page, box)
  const before = await places(s.all)
  await page.mouse.down()
  s.answers('cut')
  await s.draw([{ ...FAR, connected: false }, ...CARDS.slice(1)])
  await expect(box).toBeDisabled()
  s.answers(all)
  await s.draw(CARDS)
  await expect(card.locator('[data-sweep]')).toHaveCount(0)
  await expect(card.locator('[data-file]')).toHaveCount(0)
  await expect(box).toBeEnabled()
  await expect.poll(() => moved(s.all, before)).toEqual([])
  await page.mouse.up()
  await expect(box).toBeChecked()
  await expect(card.locator('input:checked')).toHaveCount(1)
  // The room is given back as the reader scrolls up.
  await page.mouse.wheel(0, -5000)
  await expect.poll(() => card.evaluate(e => (e.firstElementChild as HTMLElement).style.minHeight)).toBe('calc(100% + 0px)')
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('a machine added elsewhere waits behind "list changed" in the row of "+ machine"', async ({ page, d }) => {
  const s = await machinesScene(page, d)
  await s.open(CARDS)
  await s.draw(CARDS_AFTER)
  await expect(s.card('new-one')).toHaveCount(0)
  await s.all.locator('[data-act="redraw"]').first().click()
  await expect(s.card('new-one')).toBeVisible()
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

// ---- The connection's strip ----------------------------------------------------------------------

/** The to-dos under a strip the test can cut off, at a size; `under` brings a box of the list to where the strip's words are, scrolled out of it. */
async function overStrip(page: Page, d: Daemon, net: Forward, [width, toWork]: (typeof WIDTHS)[number], height: number) {
  await page.setViewportSize({ width: 1440, height: 900 })
  const older = { now: null as object | null, fails: false }
  await page.route('**/api/projects', r => {
    if (r.request().method() !== 'GET') return r.fallback()
    if (older.fails) return r.fulfill({ status: 500, json: { refused: { kind: 'broken', code: 'made.up', params: {}, message: 'made up '.repeat(40) } } })
    return rewrite(r, body => void (body.older = older.now))
  })
  await enter(page, d, 'harbor', net)
  await page.keyboard.press('2')
  await page.setViewportSize({ width, height })
  await toWork(page)
  const strip = page.locator('[data-connection]')
  await expect(strip).toHaveAttribute('data-connection', 'connected')
  await expect(page.locator('[data-put-off] input').first()).toBeAttached()
  await settled(page)
  const y = (await strip.boundingBox())!.y
  const under = () => page.locator('[data-put-off]').evaluate((list, y) => {
    const e = [...list.querySelectorAll('input')].find(e => e.getBoundingClientRect().y > y + 8)!
    let s: Element = list
    while (s.scrollHeight <= s.clientHeight || getComputedStyle(s).overflowY === 'visible') s = s.parentElement!
    s.scrollTop += e.getBoundingClientRect().y - y - 8
    return { box: Math.round(e.getBoundingClientRect().y - y), past: s.getBoundingClientRect().bottom > y + 0.5 }
  }, y)
  return { strip, y, older, under, all: page.locator('.next-page') }
}

for (const at of WIDTHS)
  for (const height of [900, 500])
    test(`the strip at the foot moves nothing, whatever it says (${at[0]} x ${height} px)`, async ({ page, d, net }) => {
      const { strip, older, under, all } = await overStrip(page, d, net, at, height)
      // It is not seen, and nothing stands on it.
      // once: the page is still, and the list was scrolled by this test.
      if (height === 500) expect(await under(), 'the list ends above the strip').toEqual({ box: 8, past: false })
      await expect(strip).toHaveCSS('height', '32px')
      const box = await strip.boundingBox()
      const before = await places(all)
      net.cut()
      await expect(strip).toHaveAttribute('data-connection', 'lost')
      await expect.poll(() => moved(all, before)).toEqual([])
      older.fails = true
      net.restore()
      await expect(strip).toHaveAttribute('data-connection', 'failed')
      await expect.poll(() => moved(all, before)).toEqual([])
      older.fails = false
      older.now = { code: 'older.start', params: { machine: `desk-${'mini-'.repeat(40)}` } }
      await strip.locator('[data-act="tryAgain"]').click()
      await expect(strip).toHaveAttribute('data-connection', 'older')
      await expect.poll(() => moved(all, before)).toEqual([])
      await expect.poll(() => strip.boundingBox()).toEqual(box)
      await page.unrouteAll({ behavior: 'ignoreErrors' })
    })

for (const position of ['fixed', 'absolute'])
  test(`the test of the rule turns red on the strip's words over a control seen there, whatever scroller it is in (${position})`, async ({ page, d, net }) => {
    const { strip, y, all } = await overStrip(page, d, net, WIDTHS[1], 500)
    await page.locator('[data-put-off]').evaluate((list, [position, y]) => {
      const e = list.appendChild(document.createElement('button'))
      e.textContent = 'over it'
      Object.assign(e.style, { position, left: '20px', top: `${y + 8}px`, height: '16px' })
    }, [position, y] as const)
    const before = await places(all)
    net.cut()
    await expect(strip).toHaveAttribute('data-connection', 'lost')
    await expect.poll(() => moved(all, before)).toEqual([expect.stringMatching(/stands where "over it" stood/)])
    await page.unrouteAll({ behavior: 'ignoreErrors' })
  })

/** Where the panel's input and output stand: text moves with them, pressable or not. */
const parts = (panel: Locator) => panel.locator('[data-io]').evaluateAll(es => es.map(e => Math.round(e.getBoundingClientRect().top)))

// Of the task that made it and of the review of that task; the seed's code is on no machine, so the test gives its commits.
// `first`: the panel is opened with one there, or before any code has arrived, which it says in more than a line.
for (const kind of ['implement', 'review'] as const)
  for (const [width, first] of [[1440, true], [970, true], [970, false]] as const)
    test(`a commit that comes while a panel is read (${kind}, ${width} px${first ? '' : ', the first code'}) waits behind "list changed", and moves nothing`, async ({ page, d, net }) => {
      const c = codeLine(d.data)
      const rows = (await d.api.get<{ items: { id: string; line: string; no: number; kind: string; state: string; after: string[] }[] }>(`/api/intents/${c.intent}/tasks`)).items
      const review = rows.find(r => r.kind === 'review' && r.state === 'delivered' && r.line === c.line)!
      const made = rows.find(r => r.id === review.after[0])!
      const no = (await d.api.get<{ intent: { no: number } }>(`/api/intents/${c.intent}`)).intent.no
      const commit = (n: number) => ({ hash: `${n}`.repeat(40), subject: `the change ${n}`, author: 'someone', date: '2026-12-01T10:00:00Z', task: `i${no}#${made.no}`, changed: { merge: false, files: 1, add: n, del: 0, paths: [`src/${n}.ts`] } })
      let commits = first ? [commit(1)] : null
      const machine = 'the machine in the other room that is switched off every evening, and again at noon'
      await page.route('**/api/lines/*/diff?patches=no', r => (commits
        ? r.fulfill({ json: { line: c.line, from: '', to: '', reading: '', files: { items: [], next: null }, commits, more_commits: false } })
        : r.fulfill({ status: 422, json: { refused: { kind: 'invalid', code: 'diff.not_arrived', params: { line: c.line }, message: 'none' } } })))
      await page.route('**/api/lines/*/code', r => r.fulfill({ json: { line: c.line, copy: { state: 'none' }, machine: { id: 'm', name: machine, link: { state: 'cut_off', since_ms: 1 } } } }))
      await page.setViewportSize({ width, height: 900 })
      await signIn(page, d, { port: net.port })
      const t = kind === 'review' ? review : made
      // A review that is still open says so of code that has none of its task's.
      const other = kind === 'review' && !first
      if (other) await page.route(`**/api/tasks/${t.id}`, async r => {
        const got = await r.fetch()
        const one = await got.json() as { task: object }
        await r.fulfill({ response: got, json: { ...one, task: { ...one.task, state: 'doing' } } })
      })
      await page.goto(`${new URL(page.url()).origin}/p/${c.project}/i/${c.intent}?task=${t.id}`)
      const panel = page.locator(`[data-task-panel="${t.id}"]`)
      await expect(panel).toContainText(!first ? machine : kind === 'review' ? 'src/1.ts' : 'the change 1')
      await settled(page)
      const before = await places(panel)
      const readAgain = async () => {
        net.cut()
        await expect(page.locator('[data-connection]')).toHaveAttribute('data-connection', 'lost')
        net.restore()
      }
      if (other) {
        commits = [{ ...commit(3), task: 'no task of this intent' }]
        await readAgain()
        await expect(panel.getByText('No changes yet')).toBeVisible()
        await expect(panel.locator('[data-changed]').getByText(machine)).toBeHidden()
        await expect.poll(() => moved(panel, before)).toEqual([])
      }
      commits = [commit(2), commit(1)]
      await readAgain()
      const came = panel.locator('[data-act="redraw"]')
      await expect(came).toBeVisible()
      await expect.poll(() => moved(panel, before)).toEqual([])
      await came.click()
      await expect(panel).toContainText(kind === 'review' ? 'src/1.ts, src/2.ts' : 'the change 2')
      await expect(came).toHaveCount(0)
      await page.unrouteAll({ behavior: 'ignoreErrors' })
    })

for (const lang of LANGS)
  for (const width of [1440, 970])
    test(`where the lines stand changes, and the picked one ends elsewhere (${lang}, ${width} px): the key, its strip and the graph stay`, async ({ page, d, net }) => {
      const c = codeLine(d.data)
      const AT = ['working', 'waiting', 'unreviewed', 'ready']
      let later = false
      await page.route(`**/api/intents/${c.intent}`, r => rewrite(r, b => {
        b.lines.filter((l: { state: string }) => l.state === 'open').forEach((l: { id: string }, n: number) => {
          if (!later) Object.assign(l, { standing: AT[n % 4], purpose: 'What it is for.' })
          else if (l.id !== c.line) Object.assign(l, { standing: AT[(n + 1) % 4] })
          else Object.assign(l, { state: 'closed', standing: undefined, purpose: long.repeat(4), handoff: b.team.lead, ended: { by: b.team.lead, at: '2026-12-29T01:00:00Z', why: long.repeat(3) } })
        })
      }))
      // The repositories' names come after the lines and make the entries wider: how many fit is worked out again then.
      let named = () => {}
      const names = new Promise<void>(ok => (named = ok))
      await page.route(`**/api/projects/${c.project}`, async r => {
        await names
        await r.continue()
      })
      await speak(page, lang)
      await page.setViewportSize({ width, height: 900 })
      await signIn(page, d, { port: net.port })
      await page.goto(`${new URL(page.url()).origin}/p/${c.project}/i/${c.intent}?view=flow`)
      const flow = page.locator('[data-flow]')
      const entry = flow.locator(`[data-line="${c.line}"]`)
      await expect(entry).toBeVisible()
      named()
      await expect(entry).toContainText(basename(c.dir))
      await entry.getByRole('button').first().click()
      await expect(flow.locator('[data-end-line]')).toBeVisible()
      await settled(page)
      const before = await places(flow)
      later = true
      net.cut()
      await expect(page.locator('[data-connection]')).toHaveAttribute('data-connection', 'lost')
      net.restore()
      await expect(entry.locator('[data-stands]')).toHaveAttribute('data-stands', 'closed')
      await expect(flow.locator('[data-ended]')).toBeVisible()
      await expect.poll(() => moved(flow, before)).toEqual([])
      await page.unrouteAll({ behavior: 'ignoreErrors' })
    })

for (const lang of LANGS)
  test(`a merge is asked for and gets each result elsewhere (${lang}): the line beside it stays, and the request is said once the key is drawn again`, async ({ page, d, net }) => {
    const c = codeLine(d.data)
    let now: object | null = null
    await page.route(`**/api/intents/${c.intent}`, r => rewrite(r, b => {
      const line = b.lines.find((l: { id: string }) => l.id === c.line)
      b.lines = [{ ...line, no: 1 }, { ...line, id: 'beside', no: 2, branch: 'feat/beside' }]
      b.merge_requests = now ? [{ id: 'asked', line: c.line, intent: c.intent, repository: line.repository, branch: line.branch, head_sha: 'a'.repeat(40), state: 'requested', result: null, shows: null, ...now }] : []
    }))
    const outcome = (outcome: object) => ({ result: { repository: 'r', request_sha: 'a'.repeat(40), outcome } })
    await speak(page, lang)
    await page.setViewportSize({ width: 1440, height: 900 })
    await signIn(page, d, { port: net.port })
    await page.goto(`${new URL(page.url()).origin}/p/${c.project}/i/${c.intent}?view=flow`)
    const key = page.locator('[data-flow] [data-line-key]')
    const beside = key.locator('[data-line="beside"]')
    await expect(beside).toContainText(basename(c.dir))
    await settled(page)
    /** The intent as it is with `next`, read again without the reader's doing. */
    const elsewhere = async (next: object) => {
      now = next
      const read = page.waitForResponse(r => new URL(r.url()).pathname === `/api/intents/${c.intent}` && r.ok())
      net.cut()
      await expect(page.locator('[data-connection]')).toHaveAttribute('data-connection', 'lost')
      net.restore()
      await (await read).finished()
      await settled(page)
    }
    const left = () => beside.evaluate(e => e.getBoundingClientRect().left)
    const asked = key.locator('[data-result]')
    let [before, at] = [await places(key), await left()]
    await elsewhere({})
    // once: the places at one instant, after the request was read.
    expect([await moved(key, before), await left()]).toEqual([[], at])
    await expect(asked).toHaveCount(0)
    await key.locator('[data-fold]').click()
    await key.getByRole('button').click()
    await expect(asked).toBeVisible()
    ;[before, at] = [await places(key), await left()]
    // The widest and the narrowest letters a commit's id can have, then the others.
    for (const [next, says] of [[outcome({ merged: { sha: 'd'.repeat(40), how: 'other' } }), 'ddddddd'], [outcome({ merged: { sha: 'f1'.repeat(20), how: 'other' } }), 'f1f1f1f'], [outcome({ failed: { note: 'a conflict' } }), null], [{ state: 'withdrawn' }, null]] as const) {
      const was = await asked.locator(':scope > :not(.invisible)').innerText()
      await elsewhere(next)
      await expect(asked.locator(':scope > :not(.invisible)')).not.toHaveText(was)
      if (says) await expect(asked.locator(':scope > :not(.invisible)')).toContainText(says)
      // once: the places at one instant, after the word changed.
      expect([await moved(key, before), await left()]).toEqual([[], at])
    }
    await page.unrouteAll({ behavior: 'ignoreErrors' })
  })

for (const width of [1440, 970])
  live(`a spike is closed and opened again elsewhere (${width} px): the line beside it stays, and what it taught is said once the key is drawn again`, async ({ page, d }) => {
    const { project, intent } = await idleTeamlead(d)
    await workersStopped(d, { project, id: intent })
    const lead = async (path: string, body: object) => expect((await d.api.post('/api/chat/post', { place: `intent:${intent}`, to: 'teamlead', text: `call POST ${path} ${JSON.stringify(body)}` })).status).toBe(200)
    type Of = { id: string; branch: string; repository: string; state: string }
    const lines = async () => (await d.api.get<{ lines: Of[] }>(`/api/intents/${intent}`)).lines
    const spike = async () => (await lines()).find(l => l.branch === 'spike/a')
    const beside = (await lines()).find(l => l.state === 'open')!
    await lead(`/api/intents/${intent}/lines`, { title: 'try it', repository: beside.repository, branch: 'spike/a', base: 'main' })
    await expect.poll(async () => (await spike()) !== undefined).toBe(true)
    const { id } = (await spike())!
    // The two alone, the spike first.
    await page.route(`**/api/intents/${intent}`, r => rewrite(r, b => {
      b.lines = [id, beside.id].map((x, n) => ({ ...b.lines.find((l: Of) => l.id === x), no: n + 1 }))
    }))
    await page.setViewportSize({ width, height: 900 })
    await signIn(page, d)
    await page.goto(`${new URL(page.url()).origin}/p/${project}/i/${intent}?view=flow`)
    const flow = page.locator('[data-flow]')
    const entry = flow.locator(`[data-line="${id}"]`)
    const learned = entry.getByText('Learned: a queue is enough')
    await expect(entry).toBeVisible()
    await settled(page)
    const key = flow.locator('[data-line-key]')
    let before = await places(key)
    const read = page.waitForResponse(r => /\/api\/messages\?ids=/.test(r.url()) && r.ok())
    await lead(`/api/lines/${id}/close`, { handoff: 'a queue is enough\nNothing else was tried.' })
    await expect(entry.locator('[data-stands]')).toHaveAttribute('data-stands', 'closed')
    await (await read).finished()
    await settled(page)
    // once: the places at one instant, after the summary was read.
    expect(await moved(key, before)).toEqual([])
    await expect(learned).toHaveCount(0)
    await key.locator('[data-fold]').click()
    await key.getByRole('button').click()
    await expect(learned).toBeVisible()
    before = await places(key)
    await lead(`/api/lines/${id}/reopen`, {})
    await expect(entry).toHaveAttribute('data-line-state', 'open')
    await expect(learned).toBeHidden()
    await expect.poll(() => moved(key, before)).toEqual([])
    await page.unrouteAll({ behavior: 'ignoreErrors' })
  })

// 970 px: the panel is narrower than the width at which input and output stand side by side.
for (const [width, height] of [[1440, 900], [1440, 640], [970, 900]] as const)
  live(`a note added to a gate is seen in its open panel, and moves nothing that can be pressed (${width} x ${height} px)`, async ({ page, d }) => {
    const { project, intent, line } = await idleTeamlead(d)
    await workersStopped(d, { project, id: intent })
    const lead = async (path: string, body: object) => expect((await d.api.post('/api/chat/post', { place: `intent:${intent}`, to: 'teamlead', text: `call POST ${path} ${JSON.stringify(body)}` })).status).toBe(200)
    const made = async () => (await d.api.get<{ items: { id: string; title: string }[] }>(`/api/intents/${intent}/tasks`)).items.find(t => t.title === 'try it out')
    await lead(`/api/intents/${intent}/tasks`, { kind: 'gate', subkind: 'test', line, title: 'try it out', text: 'Open the page and press save.' })
    await expect.poll(async () => (await made()) !== undefined).toBe(true)
    const gate = (await made())!.id
    await page.setViewportSize({ width, height })
    await signIn(page, d)
    await page.goto(`${new URL(page.url()).origin}/p/${project}/i/${intent}?task=${gate}`)
    const panel = page.locator(`[data-task-panel="${gate}"]`)
    await expect(panel).toContainText('press save')
    await settled(page)
    const before = await places(panel)
    const at = await parts(panel)
    await lead(`/api/tasks/${gate}/notes`, { text: 'Try it in Safari too.' })
    // The column is narrower than the width at which input and output stand side by side, or not:
    // seen at once, or behind the line that says one came.
    const came = panel.locator('[data-came]')
    await expect(panel.getByText('Try it in Safari too.').or(came).filter({ visible: true }).first()).toBeVisible()
    await expect.poll(() => moved(panel, before)).toEqual([])
    // once: the places at one instant, against those before.
    expect(await parts(panel)).toEqual(at)
    if (width === 970) await expect(came).toBeVisible()
    if (await came.isVisible()) await came.click()
    await expect(panel.getByText('Try it in Safari too.')).toBeVisible()
    await expect(panel.getByText(/added to what it asks/)).toBeVisible()
  })

const LONG = 'a-model-with-a-name-that-does-not-fit-beside-its-harness-on-a-line-of-a-narrow-panel'
// 400 and 440 px of the middle, where the first row and the model's line would wrap; the model recorded at the end is longer, or shorter, than what ran.
for (const [middle, ran, recorded] of [[772, 'm', 'm'], [440, 'm', 'm'], [400, 'm', 'm'], [400, 'm', LONG], [400, LONG, 'm']] as const)
  for (const [how, body, ended] of [['deliver', { note: 'done' }, 'delivered'], ['drop', { reason: 'not needed' }, 'dropped']] as const)
    live(`a task that ends (${how}) while its panel is open moves nothing in it (${middle} px, a model of ${ran.length} letters, then ${recorded.length})`, async ({ page, d }) => {
      const { project, intent, line, lead: agent } = await idleTeamlead(d)
      await workersStopped(d, { project, id: intent })
      const lead = async (path: string, body: object) => expect((await d.api.post('/api/chat/post', { place: `intent:${intent}`, to: 'teamlead', text: `call POST ${path} ${JSON.stringify(body)}` })).status).toBe(200)
      const made = async () => (await d.api.get<{ items: { id: string; title: string; state: string }[] }>(`/api/intents/${intent}/tasks`)).items.find(t => t.title === 'its own')
      await lead(`/api/intents/${intent}/tasks`, { kind: 'implement', line, title: 'its own', text: Array.from({ length: 30 }, (_, n) => `- line ${n}`).join('\n') })
      await expect.poll(async () => (await made()) !== undefined).toBe(true)
      const task = (await made())!.id
      await lead(`/api/tasks/${task}/start`, {})
      await expect.poll(async () => (await made())!.state).toBe('doing')
      await page.route('**/api/agents?*', r => rewrite(r, b => {
        for (const a of b.items) if (a.id === agent) Object.assign(a, { name: 'panel-review-worker', harness: 'codex', model: ran, runs_model: null })
      }))
      await page.route(`**/api/tasks/${task}`, r => rewrite(r, b => {
        if (b.task.state === ended) Object.assign(b.task, { asked: { harness: 'codex', model: recorded }, ran_model: null })
      }))
      if (middle < 772) await page.addInitScript(() => localStorage.setItem('workriver.next.right', '640'))
      await page.setViewportSize(middle < 772 ? { width: middle + 44 + 640, height: 900 } : { width: 1440, height: 900 })
      await signIn(page, d)
      await page.goto(`${new URL(page.url()).origin}/p/${project}/i/${intent}?task=${task}`)
      const panel = page.locator(`[data-task-panel="${task}"]`)
      await expect(panel).toContainText('Not delivered yet.')
      await expect(panel).toContainText(`codex · ${ran}`)
      // A control of the input that is there before and after.
      await expect(panel.locator('[data-io="input"]').getByRole('button', { name: 'Show more' })).toBeVisible()
      await settled(page)
      const before = await places(panel)
      const at = await parts(panel)
      await lead(`/api/tasks/${task}/${how}`, body)
      await expect(panel).not.toContainText('Not delivered yet.')
      await expect(panel).toContainText(`codex · ${recorded}`)
      await settled(page)
      await expect.poll(() => moved(panel, before)).toEqual([])
      // once: the places at one instant, against those before: the input's, and the output's under it.
      expect(await parts(panel)).toEqual(at)
      await page.unrouteAll({ behavior: 'ignoreErrors' })
    })
