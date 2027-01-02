// The long channel (page.md 21.7, P2a): items 3, 11 and 12 on the longest channel of the data
// (`year`'s 60,000-message channel with PERF_DATA; `small`'s longest, harbor's first intent,
// without), and idle CPU on that view in WebKit (decision 148).
//
// - Item 3, a click on the intent's row → its channel usable: the list's mount (its first
//   messages drawn, `chat:mount`) and its bottom alignment (`chat:bottom`) reported apart, with
//   the request's own time; the end asserted on the DOM: the newest message drawn at the bottom.
// - Item 11, paging up 50: the list scrolled to its top → the older page drawn by the virtual
//   list (not only the list's counts) and the anchor at its place, both; the anchor (the first
//   message drawn, where the top shows it: below the line of a folded run when one leads) is
//   watched on every frame of the wait and ten frames after; the page raises no error. The tier
//   is of every message shown, 50 drawn a page; a short control has those between agents folded.
// - Item 12, 10 s of scrolling up the channel from its newest, older pages coming in on the
//   way: every frame interval, the first included, and every 1 s window starting at a frame;
//   3 warm-ups and 50 samples.
// A missed blocking tier fails the script; the aim is reported.
import { signIn } from '../e2e/daemon'
import { DatabaseSync } from 'node:sqlite'
import { join } from 'node:path'
import { expect, test, type Page } from '@playwright/test'
import { idleShare, met, p95, report, samples, settledPage, stats, target, yearData, yearRequired } from './measure'

interface Long {
  project: string
  intent: string
  no: number
  state: string
  messages: number
}

let t: Awaited<ReturnType<typeof target>>
let long: Long

/** The intent channel with the most messages on its main line, read from the store before the daemon opens it. */
function longest(data: string): Long {
  const db = new DatabaseSync(`file:${join(data, 'workriver.sqlite')}?immutable=1`, { readOnly: true })
  try {
    const r = db
      .prepare(
        `SELECT m.intent_id AS intent, i.project_id AS project, i.no AS no, i.state AS state, count(*) AS messages
         FROM message m JOIN intent i ON i.id = m.intent_id WHERE m.thread_root IS NULL
         GROUP BY m.intent_id ORDER BY messages DESC LIMIT 1`,
      )
      .get() as unknown as Long
    return r
  } finally {
    db.close()
  }
}

let fullYear: boolean

test.beforeAll(async () => {
  const data = process.env.PERF_DATA
  fullYear = yearData(data)
  if (data) long = longest(data)
  t = await target()
  if (!data) {
    const ps = (await t.d.api.get('/api/projects')).items as { id: string; title: string }[]
    const harbor = ps.find(p => p.title === 'harbor')!
    const ended = (await t.d.api.get(`/api/projects/${harbor.id}/intents?state=ended`)).items as { id: string; no: number }[]
    const i1 = ended.find(i => i.no === 1)!
    // Its messages counted through the API, back page by page.
    let messages = 0
    let before: string | undefined
    do {
      const q = new URLSearchParams({ place: `intent:${i1.id}`, limit: '200', ...(before ? { before } : {}) })
      const p = await t.d.api.get(`/api/chat?${q}`)
      messages += p.messages.length
      before = p.older
    } while (before)
    long = { project: harbor.id, intent: i1.id, no: 1, state: 'done', messages }
  }
})
test.afterAll(async () => t.stop())

const scroller = '[data-conversation-list] [data-scroller]'

/** The tiers (perf.md 2), in ms at p95. */
const ITEM_3 = { aim: 200, blocking: 500 }
const ITEM_11 = { aim: 300, blocking: 1000 }

/** The page signed in, at the long intent's project with `perf=1`. */
async function open(page: Page) {
  await signIn(page, t.d, { path: `/p/${long.project}?perf=1` })
  await expect(page.locator('[data-level="two"]')).toBeVisible({ timeout: 60_000 })
}

/** Opens the long channel by the address, as a click on its row does (go → the address), waiting until it is aligned. */
async function channel(page: Page) {
  const u = new URL(page.url())
  await page.goto(`${u.origin}/p/${long.project}/i/${long.intent}?perf=1`)
  await page.waitForFunction(() => performance.getEntriesByName('chat:bottom').length > 0, null, { timeout: 60_000 })
  await settledPage(page)
}

/**
 * One opening: the click on the intent's row (on level two, or in the ended fold) → the
 * channel's marks and the newest message drawn at the bottom.
 */
function opening(page: Page, intent: string, no: number) {
  return page.evaluate(
    async ({ intent, no }) => {
      performance.clearMarks()
      performance.clearResourceTimings()
      const row = document.querySelector<HTMLElement>(`[data-level="two"] [data-intent="i${no}"] .row-main`)
      if (!row) throw new Error(`no row i${no} on level two`)
      const was = document.querySelector('[data-conversation-list]')
      // How far the newest message of the intent's list (a new list, not the one shown before)
      // is from being drawn at its bottom: its bottom from the view's, and the scroll from its
      // end; Infinity while it is not drawn.
      const off = () => {
        const list = document.querySelector<HTMLElement>('[data-conversation-list]')
        const s = list?.querySelector<HTMLElement>('[data-scroller]')
        // The last row drawn: the newest message, or the line of the run it is folded in.
        const last = [...(s?.querySelectorAll<HTMLElement>('[data-rows] > [data-row]') ?? [])].at(-1)
        if (!list || list === was || !s || !last) return Infinity
        return Math.max(Math.abs(last.getBoundingClientRect().bottom - s.getBoundingClientRect().bottom), s.scrollHeight - s.clientHeight - s.scrollTop)
      }
      const t0 = performance.now()
      row.click()
      // Usable: the first frame from which the newest message stays drawn at the bottom for five
      // frames (the list may say it is at its bottom before it is: the DOM decides), at the moment
      // its callback sees it so: not the frame's own time, its start, which comes before work the
      // page did in that frame before the callback ran (the list's drawing and its mark among it).
      let aligned = NaN
      for (let still = 0; still < 5; ) {
        await new Promise<number>(ok => requestAnimationFrame(ok))
        const now = performance.now()
        if (off() <= 2) {
          if (still++ === 0) aligned = now - t0
        } else still = 0
        if (now - t0 > 10_000) throw new Error('not aligned at the bottom within 10 s')
      }
      const mount = performance.getEntriesByName('chat:mount')[0]?.startTime ?? NaN
      const bottom = performance.getEntriesByName('chat:bottom')[0]?.startTime ?? NaN
      const rs = performance.getEntriesByType('resource') as PerformanceResourceTiming[]
      const read = rs.find(e => e.name.includes('/api/chat?') && e.name.includes(intent))
      return { mount: mount - t0, bottom: bottom - t0, aligned, request: read ? read.responseEnd - read.startTime : NaN }
    },
    { intent, no },
  )
}

test('item 3: open the long channel (a click on its intent → usable), mount and alignment apart', async ({ page, browserName }) => {
  await open(page)
  // The row to click: on level two while the intent is under way, else in the ended fold.
  const row = page.locator(`[data-level="two"] [data-intent="i${long.no}"] .row-main`)
  if (!['draft', 'delegated'].includes(long.state)) {
    // The ended ones, read whole when unfolded.
    await page.locator('[data-intents] button[aria-expanded]').click()
    await expect(row).toBeAttached({ timeout: 60_000 })
  }
  await row.scrollIntoViewIfNeeded()
  await expect(row).toBeVisible()
  const got: Awaited<ReturnType<typeof opening>>[] = []
  await samples(50, async () => {
    const r = await opening(page, long.intent, long.no)
    expect(r.mount).toBeLessThanOrEqual(r.aligned)
    got.push(r)
    // Away again: back to the project, whose own channel is shown.
    await page.goBack()
    await expect(page.locator(`[data-level="two"] [data-intent="i${long.no}"].picked`)).toHaveCount(0)
    await settledPage(page)
    return r.aligned
  })
  const s = got.slice(3)
  report({
    item: '3 open the long channel (click → its newest messages drawn at the bottom)',
    browser: browserName,
    data: t.data,
    channel: { messages: long.messages, intent: `i${long.no}`, state: long.state },
    request_ms: stats(s.map(x => x.request)),
    click_to_mount_ms: stats(s.map(x => x.mount)),
    click_to_bottom_mark_ms: stats(s.map(x => x.bottom)),
    click_to_aligned_ms: stats(s.map(x => x.aligned)),
    tiers_ms: ITEM_3,
    met: fullYear ? met(p95(s.map(x => x.aligned)), ITEM_3) : 'not measured',
  })
  // The blocking tier fails the script; the aim is reported.
  test.skip(!fullYear, yearRequired)
  expect(p95(s.map(x => x.aligned))).toBeLessThanOrEqual(ITEM_3.blocking)
})

/** A message near the newest around which the list opens with a folded run at its head. */
async function ledByFolded(): Promise<string> {
  type Sent = { id: string; recipient: string | null; author: { kind: string }; replies_shown?: boolean }
  const read = async (q: Record<string, string>): Promise<Sent[]> => (await t.d.api.get(`/api/chat?${new URLSearchParams({ place: `intent:${long.intent}`, ...q })}`)).messages
  for (const m of (await read({ limit: '200' })).reverse().slice(50)) {
    const head = (await read({ around: m.id }))[0]!
    if (head.author.kind !== 'user' && head.recipient !== null && head.recipient !== 'human' && !head.replies_shown) return m.id
  }
  throw new Error('no list of this channel opens with a folded run')
}

for (const folded of [false, true])
test(`item 11${folded ? ', the control with messages between agents folded' : ''}: paging up 50 (the top reached → the older page drawn, the anchor holding)`, async ({ page, browserName }) => {
  await open(page)
  if (folded) {
    const at = await ledByFolded()
    await page.goto(`${new URL(page.url()).origin}/p/${long.project}/i/${long.intent}?perf=1#m-${at}`)
    await expect(page.locator(`${scroller} [data-message="${at}"]`)).toBeVisible({ timeout: 15_000 })
    await settledPage(page)
  } else {
    await channel(page)
    await page.getByRole('switch', { name: 'Shown: agent → agent, workriver → agent' }).click()
    await expect(page.locator(`${scroller} [data-folded]`)).toHaveCount(0)
    await settledPage(page)
  }
  // Errors the page raises while it pages up (a ResizeObserver loop among them): none.
  const errors: string[] = []
  page.on('pageerror', e => errors.push(String(e)))
  const off: number[] = []
  // The messages of the run that leads each list, folded into one line.
  const led: number[] = []
  // 50 samples and 3 warm-ups, as many as the channel has pages above its first (all on `year`).
  const n = Math.min(folded ? 2 : 50, Math.floor(long.messages / 50) - 4)
  if (fullYear && !folded) expect(n, 'the blocking tier requires 50 paging samples').toBe(50)
  test.skip(n < 1, 'Not measured: no pages left after warm-up')
  const xs = await samples(n, async () => {
    const r = await page.evaluate(async sel => {
      const s = document.querySelector<HTMLElement>(sel)!
      let first = ''
      const top = () => {
        const a = s.querySelector<HTMLElement>(`[data-message="${first}"]`)
        return a ? a.getBoundingClientRect().top - s.getBoundingClientRect().top : Infinity
      }
      // The messages above the anchor, drawn or in a folded run's line.
      const above = () => {
        let count = 0
        for (const x of s.querySelectorAll<HTMLElement>('[data-message], [data-folded]')) {
          if (x.dataset.message === first) return count
          count += x.dataset.folded === undefined ? 1 : Number(x.dataset.folded)
        }
        return -1
      }
      const frame = () => new Promise<number>(ok => requestAnimationFrame(ok))
      const t0 = performance.now()
      // The reader's turn of the wheel lets go of the bottom (a set scrollTop alone is not the reader's).
      s.dispatchEvent(new WheelEvent('wheel', { deltaY: -1, bubbles: true }))
      s.scrollTop = 0
      // The anchor: the first message drawn, where the top shows it, with the run that leads it.
      first = s.querySelector<HTMLElement>('[data-message]')!.dataset.message!
      const place = top()
      const before = above()
      const where = () => Math.abs(top() - place)
      // Every frame from the trigger: how far the anchor is from its place. The end: the first
      // frame at which rows of the older page are drawn above the anchor and the anchor is at its
      // place; then ten frames more, the anchor still watched.
      let worst = 0
      let drawn = NaN
      for (let after = -1; after < 10; ) {
        const now = await frame()
        const at = where()
        worst = Math.max(worst, at)
        if (after >= 0) after++
        else if (above() > before && at <= 1) {
          drawn = now - t0
          after = 0
        }
        if (now - t0 > 10_000) throw new Error('no older page drawn with the anchor at its place within 10 s')
      }
      return { drawn, added: above() - before, led: before, worst }
    }, scroller)
    expect(r.added).toBe(50)
    off.push(r.worst)
    led.push(r.led)
    // The page settles (the list measures what came) before the next.
    await page.waitForTimeout(300)
    return r.drawn
  })
  const ms = stats(xs)
  report({
    item: `11${folded ? ' (control, folded)' : ''} paging up 50 (trigger → the older page drawn above the anchor, the anchor at its place)`,
    browser: browserName,
    data: t.data,
    ms,
    anchor_off_any_frame_px: stats(off.slice(3)),
    most_led_by_folded: Math.max(...led),
    page_errors: errors,
    tiers_ms: ITEM_11,
    met: fullYear && !folded ? met(p95(xs), ITEM_11) : 'not measured',
  })
  // The anchor holds on every frame of every sample; the blocking tier fails the script.
  expect(Math.max(...off.slice(3))).toBeLessThanOrEqual(1)
  expect(errors).toEqual([])
  if (folded) return void expect(led[0], 'the first list opens with a folded run').toBeGreaterThan(0)
  expect(led.every(x => x === 0)).toBe(true)
  test.skip(!fullYear, yearRequired)
  expect(p95(xs)).toBeLessThanOrEqual(ITEM_11.blocking)
})

/**
 * One 10 s scroll up the channel from its newest, 24 px a frame: every frame interval, the
 * first included, and the frames of every 1 s window, one starting at each frame (perf.md 2,
 * item 12: "over any 1 s window").
 */
function scroll(page: Page) {
  return page.evaluate(async sel => {
    const s = document.querySelector<HTMLElement>(sel)!
    // The message rows the list holds: at rest, opened, and the most in any frame of the run.
    const rows = () => s.querySelectorAll('[data-rows] [data-row]').length
    const rest = rows()
    let most = rest
    const ends: number[] = []
    // The browser keeps 250 requests, and the year's page makes more while it opens.
    performance.clearResourceTimings()
    const t0 = performance.now()
    // The reader's turn of the wheel lets go of the bottom (a set scrollTop alone is not the reader's).
    s.dispatchEvent(new WheelEvent('wheel', { deltaY: -1, bubbles: true }))
    await new Promise<void>(ok => {
      const step = (now: number) => {
        ends.push(now - t0)
        most = Math.max(most, rows())
        s.scrollTop -= 24
        if (now - t0 < 10_000) requestAnimationFrame(step)
        else ok()
      }
      requestAnimationFrame(step)
    })
    const frames = ends.map((e, k) => e - (k === 0 ? 0 : ends[k - 1]!))
    // Every window [start, start + 1 s] within the run, starting at the trigger and at each frame.
    let fewest = Infinity
    for (const start of [0, ...ends]) {
      if (start + 1000 > ends[ends.length - 1]!) break
      fewest = Math.min(fewest, ends.filter(x => x > start && x <= start + 1000).length)
    }
    // The older pages read on the way (each one put above while the view moved).
    const pages = (performance.getEntriesByType('resource') as PerformanceResourceTiming[]).filter(e => e.name.includes('/api/chat?') && e.name.includes('before=') && e.startTime >= t0).length
    return { frames: frames.length, longest: Math.max(...frames), over17: frames.filter(f => f > 17.5).length, over25: frames.filter(f => f > 25).length, fewest, pages, rest, most }
  }, scroller)
}

test('item 12 on the long channel: 10 s of scrolling up from its newest', async ({ page, browserName }) => {
  // 3 warm-ups and 50 samples (perf.md 5), each from the channel opened anew at its newest.
  test.setTimeout(30 * 60_000)
  await open(page)
  const runs: Awaited<ReturnType<typeof scroll>>[] = []
  await samples(50, async k => {
    await channel(page)
    const r = await scroll(page)
    if (k >= 3) runs.push(r)
    expect(r.pages).toBeGreaterThan(0)
    // Away, so that the next opens anew.
    await page.goto(`${new URL(page.url()).origin}/p/${long.project}?perf=1`)
    return r.longest
  })
  const fewest = Math.min(...runs.map(r => r.fewest))
  const longest = Math.max(...runs.map(r => r.longest))
  report({
    item: '12 on the long channel (10 s of scrolling up)',
    browser: browserName,
    data: t.data,
    samples: runs.length,
    longest_frame_ms: stats(runs.map(r => r.longest)),
    fewest_frames_in_1s: stats(runs.map(r => r.fewest)),
    frames_over_17_5ms: stats(runs.map(r => r.over17)),
    frames_over_25ms: stats(runs.map(r => r.over25)),
    pages_read: stats(runs.map(r => r.pages)),
    rows_held_at_rest: stats(runs.map(r => r.rest)),
    rows_held_at_most: stats(runs.map(r => r.most)),
    worst: { fewest_frames_in_1s: fewest, longest_frame_ms: Math.round(longest * 10) / 10 },
    tiers: { aim: 'no dropped frame', blocking: 'never under 30 fps over any 1 s window; no frame over 100 ms' },
    met: !fullYear ? 'not measured' : fewest >= 30 && longest <= 100 ? (runs.every(r => r.over25 === 0) ? 'aim (no interval over 1.5 frames)' : 'blocking') : 'missed',
  })
  // The blocking tier, over every window of every sample, fails the script.
  test.skip(!fullYear, yearRequired)
  expect(fewest).toBeGreaterThanOrEqual(30)
  expect(longest).toBeLessThanOrEqual(100)
})

test('idle CPU on the long channel (decision 148, WebKit)', async ({ page, browserName }) => {
  test.skip(browserName !== 'webkit', 'decision 148 is WebKit’s')
  await open(page)
  await channel(page)
  let requests = 0
  page.on('request', () => requests++)
  const r = await idleShare(page)
  report({ item: 'idle CPU (decision 148): the long channel open', browser: 'webkit', data: t.data, percent_of_one_core: r.share, requests_while_idle: requests, ...r })
  test.skip(!fullYear, yearRequired)
  expect(r.share).toBeLessThanOrEqual(1)
})
