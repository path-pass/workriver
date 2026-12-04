// The long channel (page.md 21.7, P2a): items 3, 11 and 12 on the longest channel of the data
// (`year`'s 60,000-message channel with PERF_DATA; `small`'s longest, harbor's first intent,
// without), and idle CPU on that view in WebKit (decision 148).
//
// - Item 3, a click on the intent's row → its channel usable: the list's mount (its first
//   messages drawn, `chat:mount`) and its bottom alignment (`chat:bottom`) reported apart, with
//   the request's own time; the end asserted on the DOM: the newest message drawn at the bottom.
// - Item 11, paging up 50: the list scrolled to its top → the older page drawn above
//   (`chat:older`), the anchor holding: the message that was first stays at the top of the view.
// - Item 12, 10 s of scrolling up the channel from its newest, older pages coming in on the way.
import { DatabaseSync } from 'node:sqlite'
import { join } from 'node:path'
import { expect, test, type Page } from '@playwright/test'
import { idleShare, report, samples, settledPage, stats, target } from './measure'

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

test.beforeAll(async () => {
  const data = process.env.PERF_DATA
  if (data) long = longest(data)
  t = await target()
  if (!data) {
    const ps = (await t.d.api.get('/api/projects')).items as { id: string; title: string }[]
    const harbor = ps.find(p => p.title === 'harbor')!
    const ended = (await t.d.api.get(`/api/projects/${harbor.id}/intents?state=ended`)).items as { id: string; no: number }[]
    const i1 = ended.find(i => i.no === 1)!
    // Its messages counted through the API, back page by page.
    const s = await t.d.api.get('/api/session')
    const hub = `${s.page_machine.n}:${s.page_machine.machine}`
    let messages = 0
    let before: string | undefined
    do {
      const q = new URLSearchParams({ place: `intent:${i1.id}`, hub, limit: '200', ...(before ? { before } : {}) })
      const p = await t.d.api.get(`/api/chat?${q}`)
      messages += p.messages.length
      before = p.older
    } while (before)
    long = { project: harbor.id, intent: i1.id, no: 1, state: 'done', messages }
  }
})
test.afterAll(async () => t.stop())

const scroller = '[data-conversation-list] [data-virtuoso-scroller]'

/** The page signed in, at the long intent's project with `perf=1`. */
async function open(page: Page) {
  const u = new URL(t.d.code())
  await page.goto(`${u.origin}/p/${long.project}?perf=1${u.hash}`)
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
        const s = list?.querySelector<HTMLElement>('[data-virtuoso-scroller]')
        const last = s?.querySelector<HTMLElement>(`[data-message="${list!.dataset.last}"]`)
        if (!list || list === was || !s || !last) return Infinity
        return Math.max(Math.abs(last.getBoundingClientRect().bottom - s.getBoundingClientRect().bottom), s.scrollHeight - s.clientHeight - s.scrollTop)
      }
      const t0 = performance.now()
      row.click()
      // Usable: the first frame from which the newest message stays drawn at the bottom for five
      // frames (the list may say it is at its bottom before it is: the DOM decides).
      let aligned = NaN
      for (let still = 0; still < 5; ) {
        const now = await new Promise<number>(ok => requestAnimationFrame(ok))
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
    await page.locator('[data-intents] button[aria-expanded]').click()
    // Its page of the ended ones: "more" until the row is there.
    const more = page.locator('[data-ended] > button')
    while ((await row.count()) === 0) {
      await more.click()
      await page.waitForTimeout(300)
    }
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
    tiers_ms: { aim: 200, blocking: 500 },
  })
})

test('item 11: paging up 50 (the top reached → the older page drawn, the anchor holding)', async ({ page, browserName }) => {
  await open(page)
  await channel(page)
  const moved: number[] = []
  const rests: number[] = []
  // 50 samples and 3 warm-ups, as many as the channel has pages above its first (all on `year`).
  const n = Math.min(50, Math.floor(long.messages / 50) - 4)
  const xs = await samples(n, async () => {
    const r = await page.evaluate(async sel => {
      const s = document.querySelector<HTMLElement>(sel)!
      const list = s.closest<HTMLElement>('[data-conversation-list]')!
      const held = Number(list.dataset.count)
      performance.clearMarks('chat:older')
      // The anchor: the list's first message, which the top shows once scrolled there; with the
      // older page above it, it stays at the top of the view.
      const id = list.dataset.first!
      const t0 = performance.now()
      s.scrollTop = 0
      const deadline = t0 + 10_000
      await new Promise<void>((ok, fail) => {
        const check = () =>
          performance.getEntriesByName('chat:older').length && Number(list.dataset.count) > held
            ? ok()
            : performance.now() > deadline
              ? fail(new Error('no older page drawn within 10 s'))
              : requestAnimationFrame(check)
        check()
      })
      const drawn = performance.getEntriesByName('chat:older')[0]!.startTime - t0
      // Where the anchor is, frame by frame, for ten frames: its largest move and where it ends
      // (gone from the drawn rows is a move past the view: the view's height).
      const offsets: number[] = []
      for (let f = 0; f < 10; f++) {
        await new Promise(ok => requestAnimationFrame(ok))
        const a = s.querySelector<HTMLElement>(`[data-message="${id}"]`)
        offsets.push(a ? Math.abs(a.getBoundingClientRect().top - s.getBoundingClientRect().top) : s.clientHeight)
      }
      return { drawn, added: Number(list.dataset.count) - held, moved: Math.max(...offsets), rests: offsets[offsets.length - 1]! }
    }, scroller)
    expect(r.added).toBe(50)
    // The anchor holds: once the page is drawn and measured, the first message is where it was.
    expect(r.rests).toBeLessThanOrEqual(1)
    moved.push(r.moved)
    rests.push(r.rests)
    // The page settles (Virtuoso measures what came) before the next.
    await page.waitForTimeout(300)
    return r.drawn
  })
  report({
    item: '11 paging up 50 (top reached → the older page drawn)',
    browser: browserName,
    data: t.data,
    ms: stats(xs),
    anchor_largest_move_px: stats(moved.slice(3)),
    anchor_at_rest_px: stats(rests.slice(3)),
    tiers_ms: { aim: 300, blocking: 1000 },
  })
})

test('item 12 on the long channel: 10 s of scrolling up from its newest', async ({ page, browserName }) => {
  await open(page)
  await channel(page)
  const r = await page.evaluate(async sel => {
    const s = document.querySelector<HTMLElement>(sel)!
    const list = s.closest<HTMLElement>('[data-conversation-list]')!
    const held = Number(list.dataset.count)
    const frames: number[] = []
    let last = performance.now()
    const end = last + 10_000
    await new Promise<void>(ok => {
      const step = (now: number) => {
        frames.push(now - last)
        last = now
        s.scrollTop -= 24
        if (now < end) requestAnimationFrame(step)
        else ok()
      }
      requestAnimationFrame(step)
    })
    let worst = Infinity
    let at = 0
    const ends: number[] = []
    for (const f of frames) ends.push((at += f))
    for (let w = 0; w + 1000 <= at; w += 100) worst = Math.min(worst, ends.filter(x => x > w && x <= w + 1000).length)
    const rest = frames.slice(1)
    return { frames: frames.length, max: Math.round(Math.max(...rest) * 10) / 10, over17: rest.filter(f => f > 17.5).length, over25: rest.filter(f => f > 25).length, over100: rest.filter(f => f > 100).length, worstFps: worst, pagesRead: (Number(list.dataset.count) - held) / 50 }
  }, scroller)
  report({ item: '12 on the long channel (10 s of scrolling up)', browser: browserName, data: t.data, ...r, tiers: { aim: 'no dropped frame', blocking: 'never under 30 fps over 1 s; no frame over 100 ms' } })
  expect(r.pagesRead).toBeGreaterThan(0)
})

test('idle CPU on the long channel (decision 148, WebKit)', async ({ page, browserName }) => {
  test.skip(browserName !== 'webkit', 'decision 148 is WebKit’s')
  await open(page)
  await channel(page)
  let requests = 0
  page.on('request', () => requests++)
  const r = await idleShare(page)
  report({ item: 'idle CPU (decision 148): the long channel open', browser: 'webkit', data: t.data, percent_of_one_core: r.share, requests_while_idle: requests, ...r })
  expect(r.share).toBeLessThanOrEqual(1)
})
