// The conversation (page.md 21.7, P2b): items 1, 2, 4, 5, 6, 7, 9 and 13, and idle CPU on the
// conversation in WebKit (decision 148). Each is timed inside the page, from the act (an event
// dispatched as the user's, or the navigation's start) to the first frame that shows its end, so
// no round trip of the test's own is in it. 3 warm-ups, then 50 samples; a missed blocking tier
// fails the script on `year`, the aim is reported.
//
// - Item 1: a key typed in the box → drawn; "#" → the completion drawn; a click on the recipient
//   chip → the picker drawn. ("Show all" is not sampled: a message shown whole stays whole, so
//   50 samples need 50 long messages on screen.)
// - Item 2: a click on an intent's row → its flow's nodes, the channel's newest at its bottom
//   and the counts drawn; the long channel's intent and the large graph's.
// - Item 4: the address of the longest thread → its newest reply drawn at the bottom.
// - Item 5: the address of the task whose delivery note is the longest → its head drawn (the
//   note's card is P6's: the head is what P2b draws of it).
// - Item 6: Enter → the user's message drawn at the bottom.
// - Item 7: Enter → "in progress" drawn (perf.md: the mark changes when the delivery is begun),
//   a scripted agent of the daemon's machine, bound and free; Enter → written drawn reported.
// - Item 9: another session's post answered → the message drawn in this page.
// - Item 13: a new context, signed in, the intent's address → the left column, the flow's nodes
//   and the channel's newest drawn (from the navigation's start).
import { DatabaseSync } from 'node:sqlite'
import { join } from 'node:path'
import { expect, test, type Page } from '@playwright/test'
import { idleShare, met, p95, report, samples, settledPage, stats, target, yearData, yearRequired } from './measure'

const TIERS = {
  1: { aim: 100, blocking: 200 },
  2: { aim: 200, blocking: 500 },
  4: { aim: 200, blocking: 500 },
  5: { aim: 200, blocking: 500 },
  6: { aim: 100, blocking: 200 },
  7: { aim: 100, blocking: 300 },
  9: { aim: 300, blocking: 1000 },
  13: { aim: 2500, blocking: 5000 },
} as const

interface Picked {
  project: string
  long: { intent: string; no: number }
  large: { intent: string; no: number }
  thread: { intent: string; root: string; replies: number }
  task: { intent: string; id: string; note: number }
}

let t: Awaited<ReturnType<typeof target>>
let picked: Picked
let fullYear: boolean

/** What each item measures, read from the store the daemon serves (read only, beside its writes). */
function pick(data: string): Picked {
  const db = new DatabaseSync(`file:${join(data, 'workriver.sqlite')}?mode=ro`, { readOnly: true })
  try {
    const one = <T>(sql: string) => db.prepare(sql).get() as unknown as T
    const long = one<{ intent: string; no: number; project: string }>(
      `SELECT m.intent_id AS intent, i.no AS no, i.project_id AS project FROM message m JOIN intent i ON i.id = m.intent_id
       WHERE m.thread_root IS NULL AND i.state = 'delegated' GROUP BY m.intent_id ORDER BY count(*) DESC LIMIT 1`,
    )
    const large = one<{ intent: string; no: number }>(
      `SELECT t.intent_id AS intent, i.no AS no FROM task t JOIN intent i ON i.id = t.intent_id
       WHERE i.project_id = '${long.project}' AND i.state = 'delegated' GROUP BY t.intent_id ORDER BY count(*) DESC LIMIT 1`,
    )
    const thread = one<{ intent: string; root: string; replies: number }>(
      `SELECT intent_id AS intent, thread_root AS root, count(*) AS replies FROM message
       WHERE thread_root IS NOT NULL AND project_id = '${long.project}' AND intent_id IS NOT NULL GROUP BY thread_root ORDER BY replies DESC LIMIT 1`,
    )
    const task = one<{ intent: string; id: string; note: number }>(
      `SELECT t.intent_id AS intent, t.id AS id, length(m.text) AS note FROM task t JOIN message m ON m.id = t.delivery_message_id
       JOIN intent i ON i.id = t.intent_id WHERE i.project_id = '${long.project}' ORDER BY note DESC LIMIT 1`,
    )
    return { project: long.project, long, large, thread, task }
  } finally {
    db.close()
  }
}

test.beforeAll(async () => {
  fullYear = yearData()
  t = await target()
  // Without PERF_DATA the daemon serves a copy of `small`, whose directory it names.
  const data = process.env.PERF_DATA ?? (t.d as unknown as { data: string }).data
  picked = pick(data)
})
test.afterAll(async () => t?.stop())

/** The in-page helpers' types (HELPERS sets them on the window). */
interface H {
  __until(cond: () => boolean, limit?: number): Promise<number>
  __type(el: HTMLTextAreaElement, v: string): void
  __key(el: Element, key: string): void
  /** The last row of the list is drawn at its bottom (the DOM decides, not the list's word). */
  __atBottom(): boolean
}

/** In-page helpers: the first frame at which `cond` holds; typing and keys as the browser sends them. */
const HELPERS = () => {
  const w = window as unknown as Record<string, unknown>
  w.__until = async (cond: () => boolean, limit = 10_000) => {
    const t0 = performance.now()
    for (;;) {
      const now = await new Promise<number>(ok => requestAnimationFrame(ok))
      if (cond()) return now
      if (now - t0 > limit) throw new Error('not within 10 s')
    }
  }
  w.__type = (el: HTMLTextAreaElement, v: string) => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(el, v)
    el.setSelectionRange(v.length, v.length)
    el.dispatchEvent(new Event('input', { bubbles: true }))
  }
  w.__key = (el: Element, key: string) => el.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }))
  w.__atBottom = () => {
    const list = document.querySelector<HTMLElement>('[data-conversation-list]')
    const s = list?.querySelector<HTMLElement>('[data-virtuoso-scroller]')
    const last = s?.querySelector(`[data-message="${list!.dataset.last}"]`)
    return !!s && !!last && Math.abs(last.getBoundingClientRect().bottom - s.getBoundingClientRect().bottom) <= 2 && s.scrollHeight - s.clientHeight - s.scrollTop <= 2
  }
}

async function open(page: Page, path: string) {
  const u = new URL(t.d.code())
  await page.addInitScript(HELPERS)
  await page.goto(`${u.origin}${path}${path.includes('?') ? '&' : '?'}perf=1${u.hash}`)
  await expect(page.locator('[data-level="two"], [data-level="one"]').first()).toBeVisible({ timeout: 60_000 })
}

async function goto(page: Page, path: string) {
  await page.goto(`${new URL(page.url()).origin}${path}`)
  await expect(page.locator('[data-conversation-list]')).toBeVisible({ timeout: 60_000 })
  await settledPage(page)
}


function judge(item: keyof typeof TIERS, name: string, browser: string, xs: number[], extra: Record<string, unknown> = {}) {
  report({ item: `${item} ${name}`, browser, data: t.data, ms: stats(xs), tiers_ms: TIERS[item], met: fullYear ? met(p95(xs), TIERS[item]) : 'not measured', ...extra })
  if (fullYear) expect(p95(xs), `${name}: blocking tier`).toBeLessThanOrEqual(TIERS[item].blocking)
}

/**
 * An idle teamlead of the project on the daemon's own machine (its fake harness runs), or none
 * within 60 s (right after the daemon starts, its agents are starting).
 */
async function idleLead(): Promise<{ intent: string } | undefined> {
  const s = await t.d.api.get('/api/session')
  for (const end = Date.now() + 60_000; Date.now() < end; await new Promise(r => setTimeout(r, 500))) {
    const agents = (await t.d.api.get(`/api/agents?project=${picked.project}&state=live`)).items as { role: string; state: string; machine: string; intent: string }[]
    const lead = agents.find(a => a.role === 'teamlead' && a.state === 'idle' && a.machine === s.machine.id)
    if (lead) return lead
  }
  return undefined
}

test('item 1: typing, completion, the picker in the conversation', async ({ page, browserName }) => {
  await open(page, `/p/${picked.project}/i/${picked.long.intent}`)
  await goto(page, `/p/${picked.project}/i/${picked.long.intent}`)
  const typed = await samples(50, k =>
    page.evaluate(async k => {
      const w = window as unknown as H
      const box = document.querySelector<HTMLTextAreaElement>('[data-box]')!
      const v = `x${k}`
      const t0 = performance.now()
      w.__type(box, v)
      return (await w.__until(() => box.value === v)) - t0
    }, k),
  )
  judge(1, 'a key typed in the box → drawn', browserName, typed)
  // The completion's two reads, timed by the browser: an opening's own, none (NaN) when it took
  // the answer of a read already on its way.
  const reads: { tasks: number; sidebar: number }[] = []
  const completion = await samples(50, () =>
    page.evaluate(async () => {
      const w = window as unknown as H
      const box = document.querySelector<HTMLTextAreaElement>('[data-box]')!
      w.__type(box, '')
      await w.__until(() => !document.querySelector('[data-completion]'))
      performance.clearResourceTimings()
      const t0 = performance.now()
      w.__type(box, '#')
      const at = (await w.__until(() => !!document.querySelector('[data-completion] [role="option"]'))) - t0
      w.__key(box, 'Escape')
      const rs = performance.getEntriesByType('resource') as PerformanceResourceTiming[]
      const took = (part: string) => rs.filter(e => e.name.includes(part)).map(e => e.responseEnd - e.startTime)[0] ?? NaN
      return { at, tasks: took('/tasks'), sidebar: took('/sidebar') }
    }).then(r => (reads.push(r), r.at)),
  )
  const r = reads.slice(3)
  judge(1, '"#" → the completion drawn', browserName, completion, { tasks_read_ms: stats(r.map(x => x.tasks)), intents_read_ms: stats(r.map(x => x.sidebar)) })
  const picker = await samples(50, () =>
    page.evaluate(async () => {
      const w = window as unknown as H
      const chip = document.querySelector<HTMLButtonElement>('[data-recipient-chip]')!
      const t0 = performance.now()
      chip.click()
      const at = (await w.__until(() => !!document.querySelector('[data-picker]'))) - t0
      chip.click()
      await w.__until(() => !document.querySelector('[data-picker]'))
      return at
    }),
  )
  judge(1, 'a click on the recipient chip → the picker drawn', browserName, picker)
  await page.evaluate(() => {
    const box = document.querySelector<HTMLTextAreaElement>('[data-box]')!
    ;(window as unknown as H).__type(box, '')
  })
})

test('item 2: switch to an intent, the long channel\'s and the large graph\'s', async ({ page, browserName }) => {
  await open(page, `/p/${picked.project}`)
  await expect(page.locator(`[data-level="two"] [data-intent="i${picked.long.no}"] .row-main`)).toBeVisible({ timeout: 60_000 })
  await settledPage(page)
  for (const i of [picked.long, picked.large]) {
    const xs = await samples(50, async () => {
      const ms = await page.evaluate(
        async ({ no }) => {
          const w = window as unknown as H
          const row = document.querySelector<HTMLElement>(`[data-level="two"] [data-intent="i${no}"] .row-main`)
          if (!row) throw new Error(`no row i${no}`)
          const was = document.querySelector('[data-conversation-list]')
          const t0 = performance.now()
          row.click()
          const done = () => {
            const list = document.querySelector('[data-conversation-list]')
            return list !== was && !!document.querySelector('[data-graph] [data-task]') && !!document.querySelector('[data-counts]') && w.__atBottom()
          }
          return (await w.__until(done)) - t0
        },
        { no: i.no },
      )
      await page.goBack()
      await settledPage(page)
      return ms
    })
    judge(2, `a click on i${i.no} → its flow, its channel's newest and its counts drawn`, browserName, xs, { intent: `i${i.no}` })
  }
})

test('item 4: open the long thread', async ({ page, browserName }) => {
  await open(page, `/p/${picked.project}/i/${picked.thread.intent}`)
  await goto(page, `/p/${picked.project}/i/${picked.thread.intent}`)
  const xs = await samples(50, async () => {
    const ms = await page.evaluate(
      async ({ path }) => {
        const w = window as unknown as H
        const was = document.querySelector('[data-conversation-list]')
        const t0 = performance.now()
        history.pushState(null, '', path)
        dispatchEvent(new PopStateEvent('popstate'))
        return (await w.__until(() => !!document.querySelector('[data-back]') && document.querySelector('[data-conversation-list]') !== was && w.__atBottom())) - t0
      },
      { path: `/p/${picked.project}/i/${picked.thread.intent}?thread=${picked.thread.root}` },
    )
    await page.goBack()
    await settledPage(page)
    return ms
  })
  judge(4, 'the thread\'s address → its newest reply drawn at the bottom', browserName, xs, { replies: picked.thread.replies })
})

test('item 5: a task\'s detail', async ({ page, browserName }) => {
  await open(page, `/p/${picked.project}/i/${picked.task.intent}`)
  await goto(page, `/p/${picked.project}/i/${picked.task.intent}`)
  const xs = await samples(50, async () => {
    const ms = await page.evaluate(
      async ({ path, id }) => {
        const w = window as unknown as H
        const t0 = performance.now()
        history.pushState(null, '', path)
        dispatchEvent(new PopStateEvent('popstate'))
        return (await w.__until(() => !!document.querySelector(`[data-task-head="${id}"]`))) - t0
      },
      { path: `/p/${picked.project}/i/${picked.task.intent}?task=${picked.task.id}`, id: picked.task.id },
    )
    await page.goBack()
    await settledPage(page)
    return ms
  })
  judge(5, "the task's address → its head drawn (its delivery note's card is P6's)", browserName, xs, { note_chars: picked.task.note })
})

test('items 6 and 7: own message drawn; "not delivered" to "in progress"', async ({ page, browserName }) => {
  const lead = await idleLead()
  test.skip(lead === undefined, 'Not measured: no idle teamlead on this machine in the data')
  await open(page, `/p/${picked.project}/i/${lead!.intent}`)
  await goto(page, `/p/${picked.project}/i/${lead!.intent}`)
  const got: { own: number; written: number; changed: number; restate: { started: number; took: number; reads: number } }[] = []
  const progress = await samples(50, async k => {
    const r = await page.evaluate(async k => {
      const w = window as unknown as H
      const box = document.querySelector<HTMLTextAreaElement>('[data-box]')!
      // "slow": the fake agent's turn takes 300 ms, so "in progress" is there to be drawn.
      const text = `measured ${k} slow`
      w.__type(box, text)
      const row = () => [...document.querySelectorAll('[data-conversation-list] [data-message]')].find(e => e.textContent?.includes(`measured ${k} slow`))
      performance.clearResourceTimings()
      const t0 = performance.now()
      w.__key(box, 'Enter')
      const own = (await w.__until(() => !!row())) - t0
      const written = (await w.__until(() => !!row() && !row()!.getAttribute('data-message')!.startsWith('draft:'))) - t0
      // The mark changed: begun (or already ended, when the turn ended before a frame showed it).
      const changed = (await w.__until(() => !!row()?.querySelector('[data-state="in_progress"], [data-state="took_effect"]'))) - t0
      // The read of the held deliveries whose answer drew the change (the last begun before it).
      const rs = (performance.getEntriesByType('resource') as PerformanceResourceTiming[]).filter(e => e.name.includes('/api/messages?') && e.startTime - t0 < changed)
      const last = rs[rs.length - 1]
      const restate = { started: last ? last.startTime - t0 : NaN, took: last ? last.responseEnd - last.startTime : NaN, reads: rs.length }
      await w.__until(() => !!row()?.querySelector('[data-state="took_effect"], [data-state="did_not_take_effect"]'), 30_000)
      return { own, written, changed, restate }
    }, k)
    got.push(r)
    return r.changed
  })
  const s = got.slice(3)
  judge(6, 'Enter → the own message drawn', browserName, s.map(x => x.own))
  judge(7, 'Enter → "in progress" drawn (a scripted agent, bound and free)', browserName, progress, {
    enter_to_written_drawn_ms: stats(s.map(x => x.written)),
    // The page's part: the read of the held deliveries that drew the change, when it began and how long it took.
    enter_to_deliveries_read_ms: stats(s.map(x => x.restate.started)),
    deliveries_read_ms: stats(s.map(x => x.restate.took)),
    deliveries_reads_before: stats(s.map(x => x.restate.reads)),
  })
})

test("item 9: someone's message shown", async ({ page, browserName }) => {
  await open(page, `/p/${picked.project}/i/${picked.long.intent}`)
  await goto(page, `/p/${picked.project}/i/${picked.long.intent}`)
  const xs = await samples(50, async k => {
    const text = `from elsewhere ${k}`
    const t0 = Date.now()
    const r = await t.d.api.post('/api/chat/post', { place: `intent:${picked.long.intent}`, root: null, to: null, text, draft: crypto.randomUUID() })
    expect(r.status).toBe(200)
    await expect(page.locator('[data-conversation-list] [data-message]', { hasText: text })).toBeVisible({ timeout: 10_000 })
    return Date.now() - t0
  })
  judge(9, 'a post by another session → drawn here (with the post\'s own round trip)', browserName, xs)
})

test('item 13: first open, cold and signed in', async ({ browser, browserName }) => {
  const first = await browser.newPage()
  await open(first, `/p/${picked.project}`)
  const state = await first.context().storageState()
  const origin = new URL(first.url()).origin
  await first.close()
  const xs = await samples(50, async () => {
    const ctx = await browser.newContext({ storageState: state, viewport: { width: 1440, height: 900 } })
    const page = await ctx.newPage()
    await page.addInitScript(HELPERS)
    await page.goto(`${origin}/p/${picked.project}/i/${picked.long.intent}`)
    const ms = await page.evaluate(async () => {
      const w = window as unknown as H
      // A frame's time counts from the navigation's start (the page's time origin).
      return w.__until(() => !!document.querySelector('[data-level="two"] [data-intent]') && !!document.querySelector('[data-graph] [data-task]') && w.__atBottom(), 20_000)
    })
    await ctx.close()
    return ms
  })
  judge(13, 'a new context → the left column, the flow and the channel drawn', browserName, xs)
})

test('idle CPU: the conversation left idle (WebKit)', async ({ page, browserName }) => {
  test.skip(browserName !== 'webkit', 'decision 148 is WebKit’s')
  await open(page, `/p/${picked.project}/i/${picked.long.intent}`)
  await goto(page, `/p/${picked.project}/i/${picked.long.intent}`)
  let requests = 0
  page.on('request', () => requests++)
  const r = await idleShare(page)
  report({ item: 'idle CPU (decision 148): the conversation', browser: 'webkit', data: t.data, percent_of_one_core: r.share, requests_while_idle: requests, ...r })
  test.skip(!yearData(), yearRequired)
  expect(r.share).toBeLessThanOrEqual(1)
})
