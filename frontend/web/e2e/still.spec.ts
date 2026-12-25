// The rule (page.md 10): nothing the user can press changes its place unless the user acts, and
// what is pressed is what is done. For every place that keeps it: the boxes of its controls
// before and after a change of data, without any input; and a control pressed while the data
// under it changes, each kind of outcome judged by its own sign, since a refusal by the page and
// a click that was lost both send nothing. A new place is a new row of a table here.
import type { Locator, Page } from '@playwright/test'
import { expect, fixedTest as test } from './fixtures'
import { aim, moved, places } from './still'
import { agentsScene, held, idle, order, waiting, working, type Row } from './still-agents'

const LANGS = ['en', 'zh-CN', 'ja'] as const
const speak = (page: Page, lang: string) => page.addInitScript(l => localStorage.setItem('workriver.lang', l), lang)
/** The page's width, and how its work is brought up there: narrow, the conversation is shown first. */
const WIDTHS = [[1440, async () => {}], [700, (page: Page) => page.locator('[data-width="narrow"] > nav button').nth(1).click()]] as const
const long = 'the worktree /Users/me/code/harbor.worktrees/sync-offline could not be made: the branch is checked out in another worktree'

/** One change of data that touches everything a line says, and which agents there are. */
const BEFORE: Row[] = [
  { name: 'a-lead', role: 'teamlead', ...idle, ...waiting(6) },
  { name: 'b-works', ...working(7) },
  { name: 'c-blocked', state: 'blocked', turn: 7, situation: { row: 'blocked' } },
  { name: 'd-stopped', state: 'stopped', situation: { row: 'stopped' }, start_error: long, stopped_on: 'desk-mini' },
  { name: 'e-closing', state: 'closed', situation: { row: 'close_harness_runs' } },
  { name: 'f-idle', ...idle },
  { name: 'g-again', role: 'teamlead', state: 'stopped', start_again: true, situation: { row: 'stopped' } },
  { name: 'h-works', ...working(7) },
].map(r => (r.name === 'e-closing' ? { ...r, state: 'lost' } : r) as Row)
const AFTER: Row[] = [
  { name: 'a-lead', role: 'teamlead', ...working(128), ...held('m1', 360_000, 12), orders: [order('stop', 'not_delivered_ended', { turn: 127, reason: 'turn_ended' })] },
  { name: 'b-works', ...idle },
  { name: 'bb-new', ...working(1) },
  { name: 'c-blocked', state: 'blocked', turn: 7, situation: { row: 'blocked' }, ...waiting(1), orders: [order('stop', 'did_not_take_effect', { turn: 6, reason: 'refused' })] },
  { name: 'd-stopped', state: 'stopped', situation: { row: 'stopped' }, start_error: long, stopped_on: 'desk-mini', cut_off_ms: Date.UTC(2026, 0, 1) },
  { name: 'e-closing', state: 'lost', situation: { row: 'close_harness_runs' }, leftovers: 2 },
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
      await expect.poll(() => moved(s.list, before)).toEqual([])
      await expect.poll(() => height(s.list.locator('li'))).toHaveLength(1)
      // The short words of a line are whole, side by side with the count of what waits.
      const cut = () => s.list.locator('[data-outcome], [data-stuck], [data-act="waiting"]').evaluateAll(es => es.filter(e => e.scrollWidth > e.clientWidth || e.parentElement!.scrollWidth > e.parentElement!.clientWidth + 1).map(e => e.textContent))
      await expect(s.line('a-lead').locator('[data-outcome="turn_ended"]')).toBeVisible()
      await expect(s.line('a-lead').locator('[data-stuck]')).toBeVisible()
      await expect.poll(cut).toEqual([])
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

test("the state block's link to the held message keeps its place and its message while the facts beside it change; the new message comes by redraw", async ({ page, d }) => {
  test.slow()
  const s = await agentsScene(page, d)
  const me = (more: Partial<Row>): Row => ({ name: ME, id: s.real, ...more })
  const A = me({ ...working(7), ...held('message-a', 360_000, 1) })
  const B = me({ ...working(8), ...held('message-b', 60_000, 12), leftovers: 2, file_refusal: 'older', cut_off_ms: Date.UTC(2026, 0, 1), unusable_reason: long, unusable_since_ms: Date.UTC(2026, 0, 1), orders: [order('stop', 'did_not_take_effect', { turn: 7, reason: 'refused' })] })
  const block = page.locator('[data-state-block]')
  const link = block.locator('[data-act="heldLink"]')
  const redraw = block.locator('[data-act="redrawLink"]')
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
