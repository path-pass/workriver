// An intent's flow (page.md 21.7, P3): item 16, the large intent's first layout from the data to
// the picture, in each browser; item 12 on the graph (10 s of scrolling); the memory the page's
// content process takes over repeated layouts (P0 left it to P3, on the real graph); item 15
// waits for the user's post (W22), which a scripted agent's delivery needs.
//
// P0's number (the worker's time alone, Apple M4, 1,500 nodes on 120 lines, @dagrejs/dagre
// longest-path, BT): p95 245.6 ms Chromium, 118 ms WebKit; a new worker's round trip 267.9 /
// 283 ms. Item 16 here is the whole path: the tasks' read answered (`flow:data`) to the first
// node drawn and visible.
//
// Memory: the resident size of the measured page's own content processes (checked by pid:
// `ownPage`), over 53 layouts of the large intent and over the same visits to a view without the
// flow; in Chromium also the JS heap and the DOM's node count after a forced collection.
import { signIn } from '../e2e/daemon'
import { execFileSync } from 'node:child_process'
import { join } from 'node:path'
import { expect, test, type Browser, type Page, type Request } from '@playwright/test'
import { checkFlowPan, flowUpdateTiming, updateToFrame, flowPanFrames, watchDeliveredNode } from './flowChecks'
import { report, samples, settledPage, stats, target, yearData, yearRequired } from './measure'

let t: Awaited<ReturnType<typeof target>>
let large: { project: string; intent: string; tasks: number }

test.beforeAll(async () => {
  t = await target()
  large = await largest()
})
test.afterAll(async () => t.stop())

/** The intent with the most tasks: read from the seeded store when there is one, else by the API. */
async function largest(): Promise<typeof large> {
  if (process.env.PERF_DATA) {
    const db = `file:${join(process.env.PERF_DATA, 'workriver.sqlite')}?immutable=1`
    const row = execFileSync('sqlite3', [db, "SELECT i.project_id, t.intent_id, count(*) FROM task t JOIN intent i ON i.id = t.intent_id GROUP BY t.intent_id ORDER BY 3 DESC, t.intent_id LIMIT 1"], { encoding: 'utf8' }).trim()
    const [project, intent, n] = row.split('|')
    return { project: project!, intent: intent!, tasks: Number(n) }
  }
  let best = { project: '', intent: '', tasks: -1 }
  for (const p of (await t.d.api.get('/api/projects')).items as { id: string }[])
    for (const i of (await t.d.api.get(`/api/projects/${p.id}/sidebar`)).items as { id: string; state: string }[]) {
      if (i.state !== 'delegated') continue
      const n = ((await t.d.api.get(`/api/intents/${i.id}/tasks`)).items as unknown[]).length
      if (n > best.tasks) best = { project: p.id, intent: i.id, tasks: n }
    }
  return best
}

async function open(page: Page, path: string) {
  await signIn(page, t.d, { path: `${path}${path.includes('?') ? '&' : '?'}perf=1` })
}

/** In the page: goes to `path` (as a link of the page does) and times the flow's first picture. */
function toFlow(page: Page, path: string) {
  return page.evaluate(async path => {
    performance.clearMarks()
    const t0 = performance.now()
    window.history.pushState(null, '', path)
    window.dispatchEvent(new Event('workriver:address'))
    // Drawn and visible: React Flow shows a node once it is measured.
    const shown = () => [...document.querySelectorAll<HTMLElement>('.flow-graph .react-flow__node')].some(n => getComputedStyle(n).visibility !== 'hidden')
    await new Promise<void>(ok => {
      const check = () => (performance.getEntriesByName('flow:data').length && shown() ? ok() : requestAnimationFrame(check))
      check()
    })
    const seen = performance.now()
    const data = performance.getEntriesByName('flow:data')[0]!.startTime
    return { dataToPicture: seen - data, toPicture: seen - t0, toData: data - t0, nodes: document.querySelectorAll('.flow-graph .react-flow__node').length }
  }, path)
}

test('item 16: the large intent’s first layout, from the data to the picture', async ({ page, browserName }) => {
  test.setTimeout(30 * 60_000)
  const flow = `/p/${large.project}/i/${large.intent}?view=flow`
  const away = `/p/${large.project}?view=todos`
  await open(page, away)
  await expect(page.locator('[data-level]').first()).toBeVisible({ timeout: 60_000 })
  await settledPage(page)
  const got: Awaited<ReturnType<typeof toFlow>>[] = []
  await samples(50, async () => {
    const r = await toFlow(page, flow)
    got.push(r)
    await page.evaluate(away => {
      window.history.pushState(null, '', away)
      window.dispatchEvent(new Event('workriver:address'))
    }, away)
    await expect(page.locator('[data-graph]')).toHaveCount(0)
    return r.dataToPicture
  })
  const s = got.slice(3)
  report({
    item: '16 the large intent’s first layout (flow:data → first node visible)',
    browser: browserName,
    data: t.data,
    tasks: large.tasks,
    data_to_picture_ms: stats(s.map(x => x.dataToPicture)),
    link_to_data_ms: stats(s.map(x => x.toData)),
    link_to_picture_ms: stats(s.map(x => x.toPicture)),
    nodes_drawn: stats(s.map(x => x.nodes)),
  })
})

interface Proc {
  pid: number
  ppid: number
  /** Resident size, KiB. */
  rss: number
  cmd: string
}

function procs(): Proc[] {
  return execFileSync('ps', ['-Ao', 'pid=,ppid=,rss=,command='], { encoding: 'utf8' })
    .split('\n')
    .map(l => /^\s*(\d+)\s+(\d+)\s+(\d+)\s+(.*)$/.exec(l))
    .filter(m => m !== null)
    .map(m => ({ pid: Number(m[1]), ppid: Number(m[2]), rss: Number(m[3]), cmd: m[4]! }))
}

/** This test process and every process under it: the browser it started and what that started. */
function ownTree(all: Proc[]): Set<number> {
  const mine = new Set([process.pid])
  for (let grew = true; grew; ) {
    grew = false
    for (const p of all)
      if (mine.has(p.ppid) && !mine.has(p.pid)) {
        mine.add(p.pid)
        grew = true
      }
  }
  return mine
}

const isContent = (browser: string, cmd: string) => (browser === 'webkit' ? /com\.apple\.WebKit\.WebContent/.test(cmd) : /--type=renderer/.test(cmd))

/**
 * A page in a context of the test's own, and the content processes that are its own, checked: no
 * other browser on the machine is counted (other runs may start and end theirs meanwhile).
 * Chromium's renderers are in the test's own process tree. WebKit's WebContent services are
 * started by launchd, outside it: the one that appeared while this page opened is taken when
 * exactly one did, and when the context closes it must end with it; else the run measured nothing.
 */
async function ownPage(browser: Browser, name: string, path: string) {
  const had = new Set(procs().filter(p => isContent(name, p.cmd)).map(p => p.pid))
  const context = await browser.newContext()
  const page = await context.newPage()
  await open(page, path)
  await settledPage(page)
  const now = procs()
  const tree = ownTree(now)
  const pids = now.filter(p => isContent(name, p.cmd) && !had.has(p.pid) && (name === 'webkit' || tree.has(p.pid))).map(p => p.pid)
  if (pids.length === 0 || (name === 'webkit' && pids.length !== 1)) throw new Error(`${pids.length} content processes came with this page: not measured (another ${name} run started one meanwhile?)`)
  /** The pages' content processes' resident size, MiB; each must still be there. */
  const rss = () => {
    const by = new Map(procs().map(p => [p.pid, p]))
    let kib = 0
    for (const pid of pids) {
      const p = by.get(pid)
      if (!p || !isContent(name, p.cmd)) throw new Error(`content process ${pid} went away during the run: not measured`)
      kib += p.rss
    }
    return Math.round(kib / 1024)
  }
  const close = async () => {
    await context.close()
    if (name !== 'webkit') return
    for (let k = 0; k < 100 && procs().some(p => p.pid === pids[0]); k++) await new Promise(ok => setTimeout(ok, 100))
    if (procs().some(p => p.pid === pids[0])) throw new Error(`WebContent ${pids[0]} did not end with this page: it was not its own, not measured`)
  }
  return { page, pids, rss, close }
}

test('memory over 53 layouts of the large intent (P0: measured on the real graph in P3)', async ({ browser, browserName }) => {
  test.setTimeout(30 * 60_000)
  const flow = `/p/${large.project}/i/${large.intent}?view=flow`
  const away = `/p/${large.project}?view=todos`
  const own = await ownPage(browser, browserName, away)
  const page = own.page
  // Chromium can be made to collect garbage: the JS heap left after a collection tells a leak
  // from garbage not collected yet. WebKit cannot; there the size after a quiet minute is read.
  const cdp = browserName === 'chromium' ? await page.context().newCDPSession(page) : null
  const heap = async () => {
    if (!cdp) return null
    await cdp.send('HeapProfiler.collectGarbage')
    const { nodes } = await cdp.send('Memory.getDOMCounters')
    return { heap_mib: Math.round((await cdp.send('Runtime.getHeapUsage')).usedSize / 2 ** 20), dom_nodes: nodes }
  }
  const heapBefore = await heap()
  const before = own.rss()
  let peak = before
  let firstPeak = before
  const heapAt: Record<number, Awaited<ReturnType<typeof heap>>> = {}
  const rssAt: Record<number, number> = {}
  for (let k = 0; k < 53; k++) {
    await toFlow(page, flow)
    peak = Math.max(peak, own.rss())
    if (k === 0) firstPeak = peak
    await page.evaluate(away => {
      window.history.pushState(null, '', away)
      window.dispatchEvent(new Event('workriver:address'))
    }, away)
    await expect(page.locator('[data-graph]')).toHaveCount(0)
    if ([0, 9, 29, 52].includes(k)) {
      heapAt[k + 1] = await heap()
      rssAt[k + 1] = own.rss()
    }
  }
  if (!cdp) await page.waitForTimeout(60_000)
  const settled = own.rss()
  await own.close()
  report({
    item: 'memory: the page’s own content processes’ resident size over 53 layouts',
    browser: browserName,
    data: t.data,
    tasks: large.tasks,
    pids: own.pids,
    before_mib: before,
    first_peak_mib: firstPeak,
    peak_mib: peak,
    added_mib: peak - before,
    after_collection_or_a_minute_mib: settled,
    resident_after_n_layouts_mib: rssAt,
    after_collection: cdp ? { before: heapBefore, after: heapAt } : 'not in webkit',
  })
})

test('memory, the control: 53 times to the intent’s code view (no flow) and back', async ({ browser, browserName }) => {
  test.setTimeout(30 * 60_000)
  const code = `/p/${large.project}/i/${large.intent}?view=code`
  const away = `/p/${large.project}?view=todos`
  const own = await ownPage(browser, browserName, away)
  const page = own.page
  const before = own.rss()
  let peak = before
  for (let k = 0; k < 53; k++) {
    await page.evaluate(code => {
      window.history.pushState(null, '', code)
      window.dispatchEvent(new Event('workriver:address'))
    }, code)
    await expect(page.locator('[data-later="intent.code"]')).toBeVisible()
    peak = Math.max(peak, own.rss())
    await page.evaluate(away => {
      window.history.pushState(null, '', away)
      window.dispatchEvent(new Event('workriver:address'))
    }, away)
    await expect(page.locator('[data-later="intent.code"]')).toHaveCount(0)
    // WebKit refuses more than 100 history changes in 10 s; the flow's loop is slower than that.
    await page.waitForTimeout(250)
  }
  if (browserName === 'webkit') await page.waitForTimeout(60_000)
  const settled = own.rss()
  await own.close()
  report({ item: 'memory, the control: the page’s own content processes, 53 times to a view with no flow', browser: browserName, data: t.data, pids: own.pids, before_mib: before, peak_mib: peak, added_mib: peak - before, after_a_minute_mib: settled })
})

test('item 12 on the graph: 10 s of scrolling', async ({ page, browserName }) => {

  await open(page, `/p/${large.project}/i/${large.intent}?view=flow`)
  await expect(page.locator('.flow-graph .fnode').first()).toBeVisible({ timeout: 60_000 })
  await settledPage(page)
  const r = await page.evaluate(async () => {
    const pane = document.querySelector<HTMLElement>('.flow-graph .react-flow__pane')!
    const viewport = document.querySelector<HTMLElement>('.flow-graph .react-flow__viewport')!
    const positions = [viewport.style.transform]
    const box = pane.getBoundingClientRect()
    const ends: number[] = []
    const start = performance.now()
    await new Promise<void>(ok => {
      const step = (now: number) => {
        const elapsed = now - start
        ends.push(elapsed)
        // Take the position after each two-second leg, before changing direction.
        if (elapsed >= positions.length * 2000) positions.push(viewport.style.transform)
        if (elapsed >= 10_000) return ok()
        const phase = Math.floor(Math.max(0, elapsed) / 2000) % 4
        const [dx, dy] = [[60, 0], [0, 24], [-60, 0], [0, -24]][phase]!
        pane.dispatchEvent(new WheelEvent('wheel', { deltaX: dx, deltaY: dy, clientX: box.left + box.width / 2, clientY: box.top + box.height / 2, bubbles: true, cancelable: true }))
        requestAnimationFrame(step)
      }
      requestAnimationFrame(step)
    })
    return { positions, ends }
  })
  const frames = flowPanFrames(r.positions, r.ends)
  report({ item: '12 on the graph (10 s of scrolling)', browser: browserName, data: t.data, tasks: large.tasks, ...frames })
  test.skip(!yearData(), yearRequired)
  checkFlowPan(frames)
})

// Needs the user's post (W22) for the scripted delivery. A notice says the kind only
// (services.md 4.3, U21): every open view of `work` reads again, and the reads are counted.
// The fixture records the row update before commit. The page marks its first frame with the new state.
test.fixme('item 15: row update to node drawn and the reads it made (commit to frame not measured)', async ({ page, browserName }) => {

  test.skip(!yearData(), yearRequired)
  const parts = await t.d.api.get(`/api/intents/${large.intent}`)
  const lead = parts.team.lead as string
  const post = (text: string) => t.d.api.post('/api/chat', { place: `intent:${large.intent}`, recipient: lead, text, draft: `perf-${Date.now()}-${Math.random()}` })
  await open(page, `/p/${large.project}/i/${large.intent}?view=flow`)
  await expect(page.locator('.flow-graph .fnode').first()).toBeVisible({ timeout: 60_000 })
  await settledPage(page)
  const reads: number[] = []
  const xs = await samples(50, async k => {
    // A task of the teamlead's own, made and started first (a task that arrives is news everywhere).
    const title = `perf item 15, ${k}`
    expect((await post(`call POST /api/intents/${large.intent}/tasks {"kind": "implement", "line": "${parts.lines[0].id}", "title": "${title}", "text": "x"}`)).status).toBe(200)
    await expect(page.locator('.fnode', { hasText: title })).toBeVisible({ timeout: 60_000 })
    const id = (await page.locator('.fnode', { hasText: title }).getAttribute('data-task'))!
    expect((await post(`call POST /api/tasks/${id}/start {}`)).status).toBe(200)
    await expect(page.locator(`.fnode[data-task="${id}"]`)).toHaveAttribute('data-look', 'doing', { timeout: 60_000 })
    await settledPage(page)
    const paths: string[] = []
    const track = (request: Request) => {
      const { pathname } = new URL(request.url())
      if (pathname.startsWith('/api/') && pathname !== '/api/changes') paths.push(pathname)
    }
    page.on('request', track)
    await page.evaluate(watchDeliveredNode, id)
    expect((await post(`call POST /api/tasks/${id}/deliver {"note": "done"}`)).status).toBe(200)
    const drawn = await page.waitForFunction(() => {
      const mark = performance.getEntriesByName('delivered-node')[0]
      return mark && performance.timeOrigin + mark.startTime
    }, undefined, { timeout: 60_000 })
    const ms = updateToFrame(t.data, id, await drawn.jsonValue())
    await settledPage(page)
    page.off('request', track)
    reads.push(paths.length)
    return ms
  })
  report({ item: '15 a task’s change to its node (row update → node drawn), and the requests it made', browser: browserName, data: t.data, ...flowUpdateTiming(xs), reads_per_change: stats(reads.slice(3)) })
})
