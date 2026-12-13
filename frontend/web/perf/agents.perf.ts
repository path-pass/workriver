// An agent's output (page.md 21.7, P5): item 12 on the longest output of the data (`year` with
// PERF_DATA; `small`'s without), item 14 on an idle live agent's reply, and idle CPU on the
// agents view with that output open, in WebKit (decision 148).
//
// - The longest output is the agent with the largest output file, as this machine lists them
//   (`files`, R13) whose agent works in an intent: its project and intent are read with it.
// - Item 12, 10 s of scrolling up that output from its end, older pages coming in on the way:
//   every frame interval and every 1 s window starting at a frame; 3 warm-ups and 50 samples.
//   A run's frames are rated only when its rows moved (the row at the top of the view is an
//   older one at its end) and older pages came on the way: a scroll that moved nothing cannot
//   meet a tier.
// - Item 14, produced → shown: a message posted to an idle live agent whose harness replies
//   (the fake harness's `reply`); from the `at` of the row that ends its turn, the sidecar's
//   time of its write, to the frame in which that row is drawn (one machine: the page, the sidecar and the service
//   share the clock); 3 warm-ups and 50 samples.
// - While a reply streams (the review's item 4, no tier): the fake harness's `stream`, 250 deltas
//   one each 20 ms, to an idle live agent whose output is open; per second, the frames in which
//   the output's rows changed (its redraws) and their cost: the longest frame, the frames over
//   1.5 frames, and the long tasks' time (Chromium names them); 3 replies.
// A missed blocking tier fails the script; the aim is reported.
import { expect, test, type Page } from '@playwright/test'
import { idleShare, met, p95, report, samples, settledPage, stats, target, yearData, yearRequired } from './measure'

interface Agent {
  id: string
  name: string
  project: string
  intent: string | null
  state: string
  unusable_reason: string | null
  /** 5.3's row, the service's: 15 is idle, its sidecar answering. */
  situation: { row: string }
  waits?: { held: unknown; waiting: number }
}

let t: Awaited<ReturnType<typeof target>>
let fullYear: boolean
/** The agent with the largest output, and its file's size. */
let long: { agent: Agent; bytes: number }

const ITEM_14 = { aim: 500, blocking: 2000 }

test.beforeAll(async () => {
  fullYear = yearData()
  t = await target()
  // The files of the machine the service runs on: another's are read on it.
  const here = (await t.d.api.get('/api/machines')).this as string
  // Read from the machine once it answers (its service starts with the daemon).
  let files: { agent: string; size: number }[] | undefined
  for (const until = Date.now() + 60_000; !files; ) {
    const r = await t.d.api.get(`/api/machines/${here}/processes`)
    if (r.files) files = r.files
    else if (Date.now() > until) throw new Error(`this machine's files, not read within 60 s: ${JSON.stringify(r)}`)
    else await new Promise(ok => setTimeout(ok, 1000))
  }
  // The largest of an intent's agent (a manager's output is on its project's page).
  for (const f of [...files].sort((x, y) => y.size - x.size)) {
    const agent = (await t.d.api.get(`/api/agents/${f.agent}`)).agent as Agent
    if (agent.intent !== null) {
      long = { agent, bytes: f.size }
      return
    }
  }
  throw new Error('no output file of an intent’s agent on this machine')
})
test.afterAll(async () => t.stop())

const scroller = '[data-output-list] [data-virtuoso-scroller]'

/** The page signed in, at `agent`'s output in its intent's agents view, opened at its end (`shown`: its rows, or an empty output's list). */
async function output(page: Page, agent: Agent, shown = scroller) {
  const u = new URL(t.d.code())
  await page.goto(`${u.origin}/p/${agent.project}/i/${agent.intent}?view=agents&agent=${agent.id}${u.hash}`)
  await expect(page.locator(shown)).toBeVisible({ timeout: 60_000 })
  await settledPage(page)
}

/** One 10 s scroll up the output from its end, 24 px a frame (as the long channel's, item 12). */
function scroll(page: Page) {
  return page.evaluate(async sel => {
    const s = document.querySelector<HTMLElement>(sel)!
    const list = s.closest<HTMLElement>('[data-output-list]')!
    const held = Number(list.dataset.count)
    // The row at the top of the view: the first drawn whose bottom is below the view's top.
    const top = () => {
      const edge = s.getBoundingClientRect().top
      const b = [...s.querySelectorAll('[data-seq]')].find(x => x.getBoundingClientRect().bottom > edge)
      return Number(b?.getAttribute('data-seq') ?? NaN)
    }
    const from = top()
    const ends: number[] = []
    const t0 = performance.now()
    await new Promise<void>(ok => {
      const step = (now: number) => {
        ends.push(now - t0)
        // As the reader scrolls: a turn of the wheel, then the move.
        s.dispatchEvent(new WheelEvent('wheel', { deltaY: -24 }))
        s.scrollTop -= 24
        if (now - t0 < 10_000) requestAnimationFrame(step)
        else ok()
      }
      requestAnimationFrame(step)
    })
    const frames = ends.map((e, k) => e - (k === 0 ? 0 : ends[k - 1]!))
    let fewest = Infinity
    for (const start of [0, ...ends]) {
      if (start + 1000 > ends[ends.length - 1]!) break
      fewest = Math.min(fewest, ends.filter(x => x > start && x <= start + 1000).length)
    }
    return { longest: Math.max(...frames), over17: frames.filter(f => f > 17.5).length, over25: frames.filter(f => f > 25).length, fewest, came: Number(list.dataset.count) - held, from, to: top() }
  }, scroller)
}

test('item 12 on the longest output: 10 s of scrolling up from its end', async ({ page, browserName }) => {
  test.setTimeout(30 * 60_000)
  const runs: (Awaited<ReturnType<typeof scroll>> & { older: number })[] = []
  // The older pages the page was answered, run by run.
  let older = 0
  page.on('response', r => {
    const u = new URL(r.url())
    if (u.pathname === `/api/agents/${long.agent.id}/output` && u.searchParams.has('before') && r.ok()) older++
  })
  await samples(50, async k => {
    await output(page, long.agent)
    older = 0
    const r = await scroll(page)
    if (k >= 3) runs.push({ ...r, older })
    // Away, so that the next opens anew.
    await page.goto(`${new URL(page.url()).origin}/p/${long.agent.project}`)
    return r.longest
  })
  const fewest = Math.min(...runs.map(r => r.fewest))
  const longest = Math.max(...runs.map(r => r.longest))
  // Rows moved: the row at the top at the end is older than the one at the start; older pages came.
  const still = runs.filter(r => !(r.to < r.from) || r.older === 0)
  report({
    item: '12 on the longest output (10 s of scrolling up)',
    browser: browserName,
    data: t.data,
    output_bytes: long.bytes,
    samples: runs.length,
    blocks_read_on_the_way: stats(runs.map(r => r.came)),
    older_pages_on_the_way: stats(runs.map(r => r.older)),
    runs_whose_rows_moved: runs.filter(r => r.to < r.from).length,
    runs_that_read_older_pages: runs.filter(r => r.older > 0).length,
    first_run: runs[0] && { top_at_start: runs[0].from, top_at_end: runs[0].to },
    longest_frame_ms: stats(runs.map(r => r.longest)),
    fewest_frames_in_1s: stats(runs.map(r => r.fewest)),
    frames_over_17_5ms: stats(runs.map(r => r.over17)),
    frames_over_25ms: stats(runs.map(r => r.over25)),
    worst: { fewest_frames_in_1s: fewest, longest_frame_ms: Math.round(longest * 10) / 10 },
    tiers: { aim: 'no dropped frame', blocking: 'never under 30 fps over any 1 s window; no frame over 100 ms' },
    met: !fullYear ? 'not measured' : still.length > 0 ? 'not rated: a run moved no rows or read no older page' : fewest >= 30 && longest <= 100 ? (runs.every(r => r.over25 === 0) ? 'aim (no interval over 1.5 frames)' : 'blocking') : 'missed',
  })
  test.skip(!fullYear, yearRequired)
  expect(still, 'every run moved its rows and read older pages on the way').toEqual([])
  expect(fewest).toBeGreaterThanOrEqual(30)
  expect(longest).toBeLessThanOrEqual(100)
})

/** An idle live agent of an intent, its harness usable, with nothing waiting for it, waited for (a teamlead started by the service settles there). */
async function idleAgent(): Promise<Agent> {
  const projects = (await t.d.api.get('/api/projects')).items as { id: string }[]
  const until = Date.now() + 120_000
  while (Date.now() < until) {
    for (const p of projects) {
      const live = (await t.d.api.get(`/api/agents?project=${p.id}&state=live`)).items as Agent[]
      const a = live.find(x => x.situation.row === 'idle' && x.intent !== null && x.unusable_reason === null && x.waits?.held === null && x.waits.waiting === 0)
      if (a) return a
    }
    await new Promise(r => setTimeout(r, 1000))
  }
  throw new Error('no idle live agent within 120 s')
}

test('item 14: an agent’s reply, the sidecar’s write → drawn in its open output', async ({ page, browserName }) => {
  test.setTimeout(30 * 60_000)
  const a = await idleAgent()
  await output(page, a)
  const xs = await samples(50, async k => {
    const drawn = page.evaluate(
      sel =>
        new Promise<{ seq: number; at: number }>((ok, fail) => {
          const list = document.querySelector<HTMLElement>(sel)!
          const seen = new Set([...list.querySelectorAll('[data-seq]')].map(b => b.getAttribute('data-seq')))
          const t0 = performance.now()
          // Each frame until the reply's own block is drawn with its text (its message row, the
          // block's first): its frame's time, on the epoch.
          const look = (now: number) => {
            const b = [...list.querySelectorAll<HTMLElement>('[data-block="text"]')].find(x => !seen.has(x.getAttribute('data-seq')) && x.textContent?.includes('hi'))
            if (b) return ok({ seq: Number(b.getAttribute('data-seq')), at: performance.timeOrigin + now })
            if (now - t0 > 60_000) return fail(new Error('no reply drawn within 60 s'))
            requestAnimationFrame(look)
          }
          requestAnimationFrame(look)
        }),
      '[data-output-list]',
    )
    const posted = await t.d.api.post('/api/chat/post', { place: `intent:${a.intent}`, to: `agent:${a.id}`, text: `sample ${k}: reply` })
    expect(posted.status).toBe(200)
    const d = await drawn.catch(async e => {
      // What the service holds by then, beside the page's failure.
      const last = ((await t.d.api.get(`/api/agents/${a.id}/output?limit=5`)).items as { seq: number; kind: string }[]).map(x => `${x.seq} ${x.kind}`)
      const shown = await page.evaluate(sel => {
        const l = document.querySelector<HTMLElement>(sel)!
        const sc = l.querySelector<HTMLElement>('[data-virtuoso-scroller]')!
        const seqs = [...l.querySelectorAll('[data-seq]')].map(b => b.getAttribute('data-seq'))
        return { blocks: l.dataset.count, from_bottom: sc.scrollHeight - sc.clientHeight - sc.scrollTop, drawn: `${seqs[0]}..${seqs.at(-1)}` }
      }, '[data-output-list]')
      throw new Error(`${a.name} (${a.id}), sample ${k}: ${e instanceof Error ? e.message : e}; its last rows: ${last.join(', ')}; the page: ${JSON.stringify(shown)}`)
    })
    // The row's own time, as the sidecar wrote it.
    const row = (await t.d.api.get(`/api/agents/${a.id}/output?row=${d.seq}`)).item as { at: string }
    // The agent takes the next only once idle again.
    await expect.poll(async () => ((await t.d.api.get(`/api/agents/${a.id}`)).agent as Agent).situation.row, { timeout: 60_000 }).toBe('idle')
    return d.at - Date.parse(row.at)
  })
  const ms = stats(xs)
  report({ item: '14 an agent’s live output, produced → shown (one machine)', browser: browserName, data: t.data, agent: a.name, ms, p95: p95(xs), tiers_ms: ITEM_14, met: fullYear ? met(p95(xs), ITEM_14) : 'not measured' })
  test.skip(!fullYear, yearRequired)
  expect(p95(xs)).toBeLessThanOrEqual(ITEM_14.blocking)
})

test('idle CPU on the agents view with the longest output open (decision 148, WebKit)', async ({ page, browserName }) => {
  test.skip(browserName !== 'webkit', 'decision 148 is WebKit’s')
  await output(page, long.agent)
  let requests = 0
  page.on('request', () => requests++)
  const r = await idleShare(page)
  report({ item: 'idle CPU (decision 148): the agents view, an output open', browser: 'webkit', data: t.data, percent_of_one_core: r.share, requests_while_idle: requests, ...r })
  test.skip(!fullYear, yearRequired)
  expect(r.share).toBeLessThanOrEqual(1)
})

test('while a reply streams: the output’s redraws per second and their cost (no tier)', async ({ page, browserName }) => {
  test.setTimeout(15 * 60_000)
  const a = await idleAgent()
  // An idle agent's output may be empty until the reply comes.
  await output(page, a, '[data-output-list]')
  const runs: { seconds: number; redraws_per_s: number; frames: number; longest_frame_ms: number; frames_over_25ms: number; long_tasks_ms: number | null; deltas_drawn: number }[] = []
  for (let k = 0; k < 3; k++) {
    const watched = page.evaluate(
      sel =>
        new Promise<(typeof runs)[number]>(ok => {
          // The list is read anew each time: an empty output's is replaced by its rows' once the reply comes; its parent stays.
          const list = () => document.querySelector<HTMLElement>(sel)!
          let changed = false
          new MutationObserver(() => (changed = true)).observe(list().parentElement!, { subtree: true, childList: true, characterData: true })
          let long: number | null = null
          if (PerformanceObserver.supportedEntryTypes.includes('longtask')) {
            long = 0
            new PerformanceObserver(l => l.getEntries().forEach(e => (long! += e.duration))).observe({ type: 'longtask' })
          }
          // The words of this reply: of the text blocks that were not there when it was asked.
          const seen = new Set([...list().querySelectorAll('[data-seq]')].map(b => b.getAttribute('data-seq')))
          const text = () => [...list().querySelectorAll('[data-block="text"]')].filter(b => !seen.has(b.getAttribute('data-seq'))).map(b => b.textContent ?? '').join(' ')
          const words = () => (text().match(/word\d+/g) ?? []).length
          const before = 0
          let first: number | null = null
          let last = 0
          let redraws = 0
          const ends: number[] = []
          const look = (now: number) => {
            if (first === null && words() > before) first = now
            if (first !== null) {
              ends.push(now)
              if (changed) redraws++
            }
            changed = false
            // The stream's end: its 250th word drawn, or 60 s.
            if (words() - before >= 250 || (first !== null && now - first > 60_000)) {
              last = now
              const frames = ends.map((e, i) => (i === 0 ? 0 : e - ends[i - 1]!))
              const seconds = (last - first!) / 1000
              return ok({
                seconds: Math.round(seconds * 10) / 10,
                redraws_per_s: Math.round((redraws / seconds) * 10) / 10,
                frames: ends.length,
                longest_frame_ms: Math.round(Math.max(...frames) * 10) / 10,
                frames_over_25ms: frames.filter(f => f > 25).length,
                long_tasks_ms: long === null ? null : Math.round(long),
                deltas_drawn: words() - before,
              })
            }
            requestAnimationFrame(look)
          }
          requestAnimationFrame(look)
        }),
      '[data-output-list]',
    )
    const posted = await t.d.api.post('/api/chat/post', { place: `intent:${a.intent}`, to: `agent:${a.id}`, text: `sample ${k}: stream` })
    expect(posted.status).toBe(200)
    runs.push(await watched)
    await expect.poll(async () => ((await t.d.api.get(`/api/agents/${a.id}`)).agent as Agent).situation.row, { timeout: 60_000 }).toBe('idle')
  }
  report({ item: 'while a reply streams (250 deltas, one each 20 ms): redraws per second and their cost', browser: browserName, data: t.data, agent: a.name, runs, met: 'no tier' })
})
