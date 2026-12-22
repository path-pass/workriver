// The left column (page.md 21.7, P1): its request, its draw and its update (perf.md 2, the
// sidebar's own checks, timed under items 13 and 15), and item 12 on it (10 s of scrolling).
import { signIn } from '../e2e/daemon'
import { expect, test, type Page } from '@playwright/test'
import { report, samples, stats, target } from './measure'

let t: Awaited<ReturnType<typeof target>>
let project: { id: string; title: string; count: number }

test.beforeAll(async () => {
  t = await target()
  // The open project with the most intents under way.
  const ps = (await t.d.api.get('/api/projects')).items as { id: string; title: string }[]
  const counted = await Promise.all(ps.map(async p => ({ ...p, count: await countUnderWay(p.id) })))
  project = counted.sort((a, b) => b.count - a.count)[0]!
  // Without a `year` directory: the largest project's list made long through the API itself
  // (W8), PERF_INTENTS of them (300 by default: more than `year` has under way in one project).
  const more = process.env.PERF_DATA ? 0 : Number(process.env.PERF_INTENTS ?? 300)
  for (let k = 0; k < more; k++) {
    const w = await t.d.api.post(`/api/projects/${project.id}/intents`, { title: `Made-up intent ${k + 1} for the measurement`, goal: 'A row of the list, nothing more.' })
    if (w.status !== 200) throw new Error(`W8 answered ${w.status}`)
  }
  project.count += more
})
test.afterAll(async () => t.stop())

async function countUnderWay(id: string): Promise<number> {
  let n = 0
  let after = ''
  for (;;) {
    const page = await t.d.api.get(`/api/projects/${id}/sidebar${after ? `?after=${after}` : ''}`)
    n += page.items.length
    if (!page.next) return n
    after = page.next
  }
}

async function open(page: Page) {
  await signIn(page, t.d, { path: '/?perf=1' })
  await expect(page.locator('[data-level="one"] [data-project]').first()).toBeVisible({ timeout: 60_000 })
}

/** Click → the level's mark and its next frame, in the page's clock. */
function enter(page: Page, title: string) {
  return page.evaluate(async title => {
    performance.clearMarks('left:two')
    performance.clearResourceTimings()
    const row = document.querySelector<HTMLElement>(`[data-level="one"] [data-project="${CSS.escape(title)}"] .row-main`)!
    const t0 = performance.now()
    row.click()
    await new Promise<void>(ok => {
      const check = () => (performance.getEntriesByName('left:two').length && document.querySelector('[data-level="two"] [data-intent]') ? ok() : requestAnimationFrame(check))
      check()
    })
    const marked = performance.getEntriesByName('left:two')[0]!.startTime
    const frame = await new Promise<number>(ok => requestAnimationFrame(ok))
    const rs = performance.getEntriesByType('resource').filter(e => e.name.includes('/api/')) as PerformanceResourceTiming[]
    const sidebar = rs.find(e => /\/sidebar/.test(e.name))
    return {
      draw: marked - t0,
      frame: frame - t0,
      sidebar: sidebar ? sidebar.responseEnd - sidebar.startTime : NaN,
      reads: rs.length,
      all: rs.length ? Math.max(...rs.map(e => e.responseEnd)) - Math.min(...rs.map(e => e.startTime)) : NaN,
    }
  }, title)
}

async function back(page: Page) {
  await page.getByRole('button', { name: 'All projects' }).click()
  await expect(page.locator('[data-level="one"] [data-project]').first()).toBeVisible()
}

test("the left column's request and draw (level two of the largest project)", async ({ page, browserName }) => {
  await open(page)
  const got: Awaited<ReturnType<typeof enter>>[] = []
  await samples(50, async () => {
    const r = await enter(page, project.title)
    got.push(r)
    await back(page)
    return r.draw
  })
  const s = got.slice(3)
  report({
    item: 'left column: request and draw',
    browser: browserName,
    data: t.data,
    project: { title: project.title, under_way: project.count, added_through_w8: process.env.PERF_DATA ? 0 : Number(process.env.PERF_INTENTS ?? 300) },
    sidebar_request_ms: stats(s.map(x => x.sidebar)),
    level_reads_ms: stats(s.map(x => x.all)),
    reads_per_entry: stats(s.map(x => x.reads)),
    click_to_drawn_ms: stats(s.map(x => x.draw)),
    click_to_next_frame_ms: stats(s.map(x => x.frame)),
  })
})

test("the left column's update (an intent's title changed → drawn)", async ({ page, browserName }) => {
  await open(page)
  await page.locator(`[data-level="one"] [data-project="${project.title}"] .row-main`).click()
  await expect(page.locator('[data-level="two"] [data-intent]').first()).toBeVisible()
  const first = await page.locator('[data-level="two"] [data-intent]').first().getAttribute('data-intent')
  const intent = (await t.d.api.get(`/api/projects/${project.id}/sidebar`)).items.find((i: { no: number }) => `i${i.no}` === first)
  const original = intent.title as string
  const counts: number[] = []
  const xs = await samples(50, async k => {
    const r = await page.evaluate(
      async ({ id, title, name }) => {
        const token = localStorage.getItem('workriver.session')!
        let reads = 0
        const seen = new PerformanceObserver(l => (reads += l.getEntries().filter(e => e.name.includes('/api/') && !e.name.includes('/edit')).length))
        seen.observe({ type: 'resource' })
        const row = () => document.querySelector(`[data-level="two"] [data-intent="${name}"]`)
        const t0 = performance.now()
        await fetch(`/api/intents/${id}/edit`, { method: 'POST', headers: { authorization: `Bearer ${token}`, 'content-type': 'application/json' }, body: JSON.stringify({ title }) })
        await new Promise<void>(ok => {
          const check = () => (row()?.textContent?.includes(title) ? ok() : requestAnimationFrame(check))
          check()
        })
        const t1 = performance.now()
        await new Promise(ok => setTimeout(ok, 300))
        seen.disconnect()
        return { ms: t1 - t0, reads }
      },
      { id: intent.id, title: `${original} · ${k}`, name: first },
    )
    counts.push(r.reads)
    return r.ms
  })
  await t.d.api.post(`/api/intents/${intent.id}/edit`, { title: original })
  report({ item: "left column: update (write sent → row drawn; item 15's path)", browser: browserName, data: t.data, ms: stats(xs), reads_per_update: stats(counts.slice(3)) })
})

test('item 12 on the left column: 10 s of scrolling', async ({ page, browserName }) => {
  await open(page)
  await page.locator(`[data-level="one"] [data-project="${project.title}"] .row-main`).click()
  await expect(page.locator('[data-level="two"] [data-intent]').first()).toBeVisible()
  // The ended intents unfolded too, so that the list is long enough to scroll.
  await page.locator('[data-intents] button[aria-expanded]').click()
  await page.waitForTimeout(1000)
  const r = await page.evaluate(async () => {
    const scroller = document.querySelector<HTMLElement>('[data-intents] [data-virtuoso-scroller], [data-intents] [data-testid="virtuoso-scroller"]') ?? document.querySelector<HTMLElement>('[data-intents] > div')!
    const range = scroller.scrollHeight - scroller.clientHeight
    const frames: number[] = []
    let last = performance.now()
    const end = last + 10_000
    let dir = 1
    await new Promise<void>(ok => {
      const step = (now: number) => {
        frames.push(now - last)
        last = now
        scroller.scrollTop += dir * 24
        if (scroller.scrollTop <= 0) dir = 1
        if (scroller.scrollTop >= range) dir = -1
        if (now < end) requestAnimationFrame(step)
        else ok()
      }
      requestAnimationFrame(step)
    })
    // Frames a second, over every 1 s window.
    let worst = Infinity
    let t = 0
    const at: number[] = []
    for (const f of frames) at.push((t += f))
    for (let s = 0; s + 1000 <= t; s += 100) worst = Math.min(worst, at.filter(x => x > s && x <= s + 1000).length)
    return { range, frames: frames.length, max: Math.max(...frames.slice(1)), over25: frames.filter(f => f > 25).length, over100: frames.filter(f => f > 100).length, worstFps: worst }
  })
  report({ item: '12 on the left column (10 s of scrolling)', browser: browserName, data: t.data, ...r })
  expect(r.range).toBeGreaterThan(0)
})
