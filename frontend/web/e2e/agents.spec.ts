// An intent's agents (page.md 5.3, 21.7's P5): the list and each line by 5.3's table, the
// user's acts on a line, what waits, the output and its rows, processes. On `small`, whose
// agents are fake-harness scripts with real sidecars; the user's messages to them are posted
// through the API, the user's own acts are clicks and keys on the page.
import type { Page } from '@playwright/test'
import { execFileSync } from 'node:child_process'
import { chmodSync, existsSync, statSync } from 'node:fs'
import { request } from 'node:http'
import { join } from 'node:path'
import type { Agent } from '../src/next/api/wire'
import { lostWorker, project, signIn, type Daemon } from './daemon'
import { atFirstMeasured, expect, fixedTest, launchTest, placeOf, positioned, processSeed, rewrite, running, settled, test, visibility, workersStopped } from './fixtures'

/** Harbor's intent `no`, and its live agents as the service lists them now. */
async function intentOf(d: Daemon, no: number) {
  const p = await project(d, 'harbor')
  const i = p.intent(no)
  const live = async () => (await d.api.get<{ items: Agent[] }>(`/api/agents?project=${p.id}&intent=${i.id}&state=live`)).items
  return { project: p.id, id: i.id, no, live }
}

/** Opens an intent's agents view, signed in, with `agent` picked when named. */
async function openAgents(page: Page, d: Daemon, i: { project: string; id: string }, agent?: string) {
  await signIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${i.project}/i/${i.id}?view=agents${agent ? `&agent=${agent}` : ''}`)
  await expect(page.locator('[data-agents] section').first()).toBeVisible()
  // The list read (the output beside it reads on its own).
  await expect(page.locator('[data-agents] > section').first().locator('[data-placeholder]')).toHaveCount(0)
}

const line = (page: Page, id: string) => page.locator(`li[data-agent="${id}"]`)

test('the list: the teamlead first, then the workers by name, each with its role, start number and the row the service decided', async ({ page, d }) => {
  const i = await intentOf(d, 13)
  await workersStopped(d, i)
  await until(i, 'teamlead', a => a.situation.row === 'working')
  await openAgents(page, d, i)
  await settled(page)
  const agents = await i.live()
  const lead = agents.find(a => a.role === 'teamlead')!
  const workers = agents.filter(a => a.role === 'worker').sort((x, y) => x.name.localeCompare(y.name))
  await expect(page.locator('[data-live] > li')).toHaveCount(agents.length)
  await expect.poll(() => page.locator('[data-live] > li').evaluateAll(ls => ls.map(l => l.getAttribute('data-agent')))).toEqual([lead.id, ...workers.map(w => w.id)])
  for (const a of agents) {
    await expect(line(page, a.id)).toHaveAttribute('data-row', a.situation.row)
    await expect(line(page, a.id).locator('[data-start]')).toHaveText(`start ${a.generation}`)
  }
  await expect(line(page, lead.id)).toContainText('teamlead')
  // Rows 12 and 12a: the state as last stated, the harness that cannot be used beside it.
  const quota = agents.find(a => a.name === 'worker-out-3')!
  await expect(line(page, quota.id).locator('[data-says]')).toContainText('stopped')
  await expect(line(page, quota.id).locator('[data-fact]')).toContainText('waiting for quota, since')
  await expect(line(page, agents.find(a => a.name === 'worker-out-1')!.id).locator('[data-fact]')).toContainText('its sign-in expired, since')
})

test('what waits under a line: held at an unconfirmed message, "may be stuck" past 30 s; a stop that ended with its reason', async ({ page, d }) => {
  const i13 = await intentOf(d, 13)
  await openAgents(page, d, i13)
  const held = (await i13.live()).find(a => a.name === 'worker-2')!
  await expect(line(page, held.id).locator('[data-fact]')).toContainText(/held at an unconfirmed message for \d+/)
  // Begun long before the seed's end: past 30 s, the orange hint, on the line (decision 149).
  await expect(line(page, held.id).locator('[data-stuck]')).toHaveText('may be stuck')
  await expect(line(page, held.id).locator('[data-whole]')).toContainText('may be stuck: stop its turn or close it')
  const i14 = await intentOf(d, 14)
  await openAgents(page, d, i14)
  const stopped = (await i14.live()).find(a => a.name === 'worker-1')!
  await expect(line(page, stopped.id).locator('[data-outcome="turn_ended"]')).toHaveText('turn 3 ended')
  await expect(line(page, stopped.id).locator('[data-whole]')).toContainText('your stop of turn 3: not delivered: that turn has ended')
})

fixedTest.describe('fixed agents', () => {
  fixedTest('the closed agents are folded and read once; a closed blind worker keeps its role but no longer waits for questions', async ({ page, d }) => {
    const p = await project(d, 'harbor')
    const closedOnes = (await d.api.get<{ items: (Agent & { intent: string; blind: string | null })[] }>(`/api/agents?project=${p.id}&state=closed`)).items
    const reviewer = closedOnes.find(a => a.blind !== null)!
    const i = { project: p.id, id: reviewer.intent }
    const reads: string[] = []
    page.on('request', r => r.url().includes('state=closed') && reads.push(r.url()))
    await openAgents(page, d, i)
    await settled(page)
    // The conversation reads them for its names (chat/agents.ts): the view takes that read.
    const before = reads.length
    await page.locator('[data-closed-fold]').click()
    await expect(page.locator('[data-closed] > li').first()).toBeVisible()
    await settled(page)
    expect(reads, 'no read on unfolding').toHaveLength(before)
    const mine = closedOnes.filter(a => a.intent === reviewer.intent)
    await expect(page.locator('[data-closed-fold]')).toHaveText(`closed (${mine.length})`)
    await expect(line(page, reviewer.id).locator('[data-says]')).toHaveText('closed by workriver')
    await expect(line(page, reviewer.id)).toContainText('blind worker')
    const closed = line(page, reviewer.id)
    await expect(closed.locator('[data-fact]')).toHaveText('it stays closed')
    await expect(closed.locator('[data-more]')).toHaveCount(0)
    await closed.locator('[data-pick]').hover()
    await expect(page.getByRole('tooltip')).toContainText('it stays closed')
    await expect(page.getByRole('tooltip')).not.toContainText('blind:')
    await closed.locator('[data-pick]').click()
    await expect(page.locator('[data-state-block]')).toContainText('it stays closed')
    await expect(page.locator('[data-state-block]')).not.toContainText('blind:')
  })
})

test('a line shows its facts on hover and on focus, and its id is copied', async ({ page, d, context, browserName }) => {
  const i = await intentOf(d, 13)
  await openAgents(page, d, i)
  const w = (await i.live()).find(a => a.name === 'worker-1')!
  await line(page, w.id).locator('[data-pick]').focus()
  const full = (await d.api.get<{ agent: Agent & { harness: string; runs_model: string | null; runs_version: string | null } }>(`/api/agents/${w.id}`)).agent
  await expect(page.getByRole('tooltip')).toContainText(`harness: ${full.harness}`)
  await expect(page.getByRole('tooltip')).toContainText(full.runs_model ? `runs: ${full.runs_model} ${full.runs_version ?? ''}`.trim() : 'runs: not reported')
  await line(page, w.id).locator('[data-pick]').click()
  await expect(page).toHaveURL(new RegExp(`agent=${w.id}`))
  await expect(line(page, w.id)).toHaveClass(/picked/)
  if (browserName === 'chromium') {
    await context.grantPermissions(['clipboard-read', 'clipboard-write'])
    await line(page, w.id).hover()
    await line(page, w.id).getByRole('button', { name: 'copy id' }).click()
    await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe(w.id)
  }
})

/** Waits until the service lists agent `name` of `i` in a state that `ok` takes. */
async function until(i: Awaited<ReturnType<typeof intentOf>>, name: string, ok: (a: Agent) => boolean) {
  let got: Agent | undefined
  await expect.poll(async () => ((got = (await i.live()).find(a => a.name === name)) !== undefined && ok(got))).toBe(true)
  return got!
}

test('W28: stop turn names the turn the line shows, asks nothing, and its stop is sent; its hint only while something waits', async ({ page, d }) => {
  const i = await intentOf(d, 13)
  // The teamlead takes the user's waiting "hold" when it is up: a turn that runs until stopped, with more waiting behind it.
  const lead = await until(i, 'teamlead', a => a.situation.row === 'working' && (a.waits?.waiting ?? 0) > 0)
  await openAgents(page, d, i)
  const stop = line(page, lead.id).locator('[data-act="stop"]')
  await stop.hover()
  await expect(page.getByRole('tooltip')).toHaveText('Stops only this turn; what waits is given to it next')
  const sent = page.waitForRequest(r => r.method() === 'POST' && r.url().endsWith(`/api/agents/${lead.id}/stop`))
  await stop.click()
  expect((await sent).postDataJSON()).toEqual({ generation: lead.generation, turn: lead.turn })
  await expect(page.getByRole('dialog')).toHaveCount(0)
  await expect(line(page, lead.id).locator('[data-whole]')).toContainText(`your stop of turn ${lead.turn}: stop sent`)
})

test('W28: with nothing waiting for the agent, stop turn has no hint', async ({ page, d }) => {
  const i = await intentOf(d, 13)
  const lead = await until(i, 'teamlead', a => a.situation.row === 'working')
  await page.route('**/api/agents?*', r =>
    rewrite(r, body => {
      for (const a of body.items) if (a.id === lead.id) a.waits = { held: null, waiting: 0 }
    }),
  )
  await openAgents(page, d, i)
  const stop = line(page, lead.id).locator('[data-act="stop"]')
  await stop.hover()
  await stop.focus()
  await page.waitForTimeout(800)
  await expect(page.getByRole('tooltip')).toHaveCount(0)
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test("W29: close a worker: asked once in a worker's words, then closed by you", async ({ page, d }) => {
  const i = await intentOf(d, 13)
  await openAgents(page, d, i)
  await settled(page)
  const w = (await i.live()).find(a => a.name === 'worker-1')!
  await line(page, w.id).locator('[data-act="close"]').click()
  const dialog = page.getByRole('dialog', { name: 'Close worker-1' })
  await expect(dialog).toContainText('Close worker-1? Its turn is stopped and its processes are ended. It stays closed: nobody can start it again. Its teamlead can start another worker for the task.')
  const sent = page.waitForRequest(r => r.method() === 'POST' && r.url().endsWith(`/api/agents/${w.id}/close`))
  await dialog.getByRole('button', { name: 'Close it' }).click()
  expect((await sent).postDataJSON()).toEqual({ generation: w.generation })
  await expect(dialog).toHaveCount(0)
  await expect(line(page, w.id).locator('[data-says]')).toHaveText('closed by you')
  // It stays in its place until the user redraws the list.
  await page.locator('[data-act="redraw"]').click()
  await expect(page.locator(`[data-live] li[data-agent="${w.id}"]`)).toHaveCount(0)
  await page.locator('[data-closed-fold]').click()
  await expect(line(page, w.id).locator('[data-says]')).toHaveText('closed by you')
  await expect(line(page, w.id).locator('[data-act]')).toHaveCount(0)
  await expect(line(page, w.id)).toContainText('it stays closed')
})

test("W29: a teamlead's close asks in its own words, and cancelling sends nothing; close is not disabled while it starts", async ({ page, d }) => {
  const i = await intentOf(d, 13)
  const lead = (await i.live()).find(a => a.role === 'teamlead')!
  // Its line as while it starts (5.3 row 7), whatever it is by now.
  await page.route('**/api/agents?*', r =>
    rewrite(r, body => {
      for (const a of body.items) if (a.id === lead.id) Object.assign(a, { state: 'starting', situation: { row: 'starting' } })
    }),
  )
  const posts: string[] = []
  page.on('request', r => r.method() === 'POST' && posts.push(r.url()))
  await openAgents(page, d, i)
  await expect(line(page, lead.id).locator('[data-says]')).toHaveText('starting')
  const close = line(page, lead.id).locator('[data-act="close"]')
  await expect(close).toBeEnabled()
  await close.click()
  const dialog = page.getByRole('dialog', { name: 'Close teamlead' })
  await expect(dialog).toContainText('Close it? Its turn is stopped and its processes are ended. It stays closed until you start it again.')
  await dialog.getByRole('button', { name: 'Cancel' }).click()
  await expect(dialog).toHaveCount(0)
  expect(posts.filter(u => u.includes('/close'))).toEqual([])
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

function startedTeamlead(no: number, ready: (agent: Agent) => boolean) {
  return launchTest(async ({ d }) => {
    const i = await intentOf(d, no)
    return async () => ({ i, lead: await until(i, 'teamlead', ready) })
  })
}

const runningLeadTest = startedTeamlead(13, running)

runningLeadTest("W13 on a teamlead's line: start again where its row offers it; the service's refusal in place", async ({ page, d, started: { i, lead } }) => {
  await page.route('**/api/agents?*', r =>
    rewrite(r, body => {
      for (const a of body.items) if (a.id === lead.id) Object.assign(a, { state: 'stopped', start_again: true, start_error: { kind: 'text', text: 'made up' }, situation: { row: 'stopped' } })
    }),
  )
  await openAgents(page, d, i)
  await expect(line(page, lead.id).locator('[data-says]')).toHaveText('stopped: made up')
  const answered = page.waitForResponse(r => r.request().method() === 'POST' && r.url().endsWith(`/api/intents/${i.id}/start-again`))
  await line(page, lead.id).locator('[data-act="startAgain"]').click()
  expect((await answered).status()).toBe(422)
  await expect(line(page, lead.id).locator('[data-outcome]')).toHaveText('not done')
  await expect(line(page, lead.id).locator('[data-fact="why"]')).not.toBeEmpty()
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

/** The output's list, and its rows by their first `seq`. */
const output = (page: Page) => page.locator('[data-output-list]')
const block = (page: Page, seq: number) => page.locator(`[data-output-list] [data-seq="${seq}"]`)

/** Reads every output page of `limit` rows (so a short output still comes in pages). */
async function smallPages(page: Page, limit: number) {
  await page.route(u => /\/api\/agents\/[^/]+\/output$/.test(u.pathname) && !u.searchParams.has('row'), r => {
    const u = new URL(r.request().url())
    u.searchParams.set('limit', String(limit))
    return r.continue({ url: u.toString() })
  })
}

test.describe('a split output row', () => {
  // Extend just the sidecar fixture before startup. The real sender brings the rows across.
  test.use({ seeded: { profile: 'small', options: { edit: `
    ATTACH (SELECT substr(file, 1, length(file)-length('workriver.sqlite')) || 'agents/' || a.id || '/output.sqlite'
            FROM pragma_database_list, agent a JOIN intent i ON a.intent_id=i.id JOIN project p ON i.project_id=p.id
            WHERE pragma_database_list.name='main' AND p.title='harbor' AND i.no=13 AND a.name='worker-1') AS source;
    INSERT INTO source.event(generation,turn,kind,at,body) VALUES
      (1,1,'notice','2026-01-01T00:00:00Z','{"text":"before split","show":true}'),
      (1,1,'notice','2026-01-01T00:00:01Z',json_object('text',hex(zeroblob(3*1024*1024)),'show',json('true'))),
      (1,1,'notice','2026-01-01T00:00:02Z','{"text":"after split","show":true}');` } } })

  test('the whole size between its two neighbours', async ({ page, d }) => {
    const i = await intentOf(d, 13)
    const w = (await i.live()).find(a => a.name === 'worker-1')!
    await openAgents(page, d, i, w.id)
    const rows = output(page).locator('[data-seq][data-kind="notice"]').filter({ hasText: /before split|too large to show here|after split/ })
    await expect(rows).toHaveText([/before split/, /notice, 6\s*MB,/, /after split/])
  })

  // Before the page told the list its new place in the step that moves the view, the last rows went
  // and came back when rows were measured taller than assumed: here in 5 of 30 openings in the
  // image's WebKit, by chance. 'while rows are added to a shown output' below met it each time.
  test('while an output is shown and the reader does nothing, a row once drawn at its end is never taken out', async ({ page, d }) => {
    // From the moment the row 'after split' is first drawn in the shown list: whether that row, by
    // its own file, start and number, is still drawn in the open output, whenever that changes.
    // Read at the page's changes, not at frames: the row can go and come between two of them, and
    // a test or a press finds the page as it is then.
    await page.addInitScript(() => {
      const w = window as unknown as { drawn: [ms: number, drawn: boolean][] }
      w.drawn = []
      let row: string | undefined
      const shown = (e: Element | null | undefined) => !!e && getComputedStyle(e).visibility !== 'hidden'
      new MutationObserver(() => {
        const open = document.querySelector('[data-output]')
        if (!open) return
        if (row === undefined) {
          const e = [...open.querySelectorAll<HTMLElement>('[data-output-list] [data-kind="notice"][data-seq]')].find(e => e.textContent!.includes('after split'))
          if (!shown(e)) return
          row = ['file', 'generation', 'seq'].map(k => (e!.dataset[k] === undefined ? `:not([data-${k}])` : `[data-${k}="${e!.dataset[k]}"]`)).join('')
        }
        const drawn = shown(open.querySelector(`[data-output-list] ${row}`))
        if (drawn !== w.drawn.at(-1)?.[1]) w.drawn.push([Math.round(performance.now()), drawn])
      }).observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ['style'] })
    })
    const i = await intentOf(d, 13)
    const w = (await i.live()).find(a => a.name === 'worker-1')!
    await openAgents(page, d, i, w.id)
    await expect(output(page).getByText('after split')).toBeVisible()
    await settled(page)
    // once: what the page recorded, change by change.
    const drawn = await page.evaluate(() => (window as unknown as { drawn: [ms: number, drawn: boolean][] }).drawn)
    expect(drawn.map(([, is]) => is), `the row drawn, then never gone, of [ms, drawn] ${JSON.stringify(drawn)}`).toEqual([true])
  })
})

test('the output opens at its end, reads older pages above as it is scrolled up, and names its task', async ({ page, d }) => {
  const i = await intentOf(d, 13)
  const w = (await i.live()).find(a => a.name === 'worker-1')!
  const all = (await d.api.get<{ items: { seq: number; kind: string }[] }>(`/api/agents/${w.id}/output?limit=500`)).items
  const tasks = (await d.api.get<{ items: { id: string; no: number; agent: string | null; state: string }[] }>(`/api/intents/${i.id}/tasks`)).items
  const doing = tasks.find(x => x.agent === w.id && x.state === 'doing')
  await smallPages(page, 8)
  const before: string[] = []
  page.on('request', r => r.url().includes(`/api/agents/${w.id}/output`) && new URL(r.url()).searchParams.has('before') && before.push(r.url()))
  await openAgents(page, d, i, w.id)
  await expect(page.locator('[data-its-task]')).toHaveAttribute('data-its-task', doing?.id ?? '')
  if (!doing) await expect(page.locator('[data-its-task]')).toHaveText('no task')
  // At its end: the last row drawn, the view at the bottom.
  const shown = all.filter(x => x.kind !== 'frame' && x.kind !== 'delta')
  await expect(block(page, shown.at(-1)!.seq)).toBeVisible()
  const scroller = output(page).locator('[data-virtuoso-scroller]')
  // The notice above the output can still grow after the last row is visible.
  await expect.poll(() => scroller.evaluate(e => e.scrollHeight - e.clientHeight - e.scrollTop)).toBeLessThanOrEqual(2)
  // Scrolled up to its start, page by page: the launch row is the first.
  const launch = block(page, all[0]!.seq)
  await expect.poll(async () => {
    await scroller.evaluate(e => {
      // The reader's own move (a turn of the wheel), then to the top.
      e.dispatchEvent(new WheelEvent('wheel', { deltaY: -1 }))
      e.scrollTop = 0
    })
    return launch.count()
  }).toBe(1)
  await expect(launch).toBeVisible()
  await expect(launch).toHaveAttribute('data-kind', 'launch')
  expect(before.length).toBeGreaterThan(2)
  // Each page above read once: told of a move twice (by the page, then by the browser), the list
  // asks for no page again.
  expect(new Set(before).size, before.join('\n')).toBe(before.length)
})

test('while rows are added to a shown output, the last rows drawn are never taken out, and no frame is painted with room below them', async ({ page, d }) => {
  // The last row drawn, by its own number, at the page's changes and not at frames (as above).
  await page.addInitScript(() => {
    const w = window as unknown as { last: number[]; room: number[]; read: number[] }
    w.last = []
    w.room = []
    w.read = []
    new MutationObserver(() => {
      const list = document.querySelector('[data-output-list] [data-testid="virtuoso-item-list"]')
      if (!list || getComputedStyle(list).visibility === 'hidden') return
      const last = Math.max(-1, ...[...list.querySelectorAll<HTMLElement>('[data-seq]')].map(e => Number(e.dataset.seq)))
      if (last !== w.last.at(-1)) w.last.push(last)
    }).observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ['style'] })
    // The room between the last row and the view's end in each frame, as it is painted: an observer
    // made anew at each frame is called after every other of the page, and just before the paint.
    let sizes: ResizeObserver | undefined
    const frame = () => {
      sizes?.disconnect()
      sizes = new ResizeObserver(() => {
        const list = document.querySelector('[data-output-list] [data-testid="virtuoso-item-list"]')
        const view = list?.closest('[data-virtuoso-scroller]')
        if (!list?.lastElementChild || !view || getComputedStyle(list).visibility === 'hidden') return
        const room = Math.round(view.getBoundingClientRect().bottom - list.lastElementChild.getBoundingClientRect().bottom)
        if (room > 1) w.room.push(room)
        // What the reading saw: the last row there is.
        const seq = Number(list.lastElementChild.querySelector<HTMLElement>('[data-seq]')?.dataset.seq)
        if (seq !== w.read.at(-1)) w.read.push(seq)
      })
      sizes.observe(document.documentElement)
      requestAnimationFrame(frame)
    }
    requestAnimationFrame(frame)
  })
  const i = await intentOf(d, 13)
  const w = (await i.live()).find(a => a.name === 'worker-1')!
  // Made-up rows of many heights, most taller than the list assumes of a row it has not measured:
  // a page of 60, then, once it is shown, 25 pages of 3, each its own change of the list.
  const [opened, all] = [60, 135]
  const rows = (from: number, to: number) =>
    Array.from({ length: to - from + 1 }, (_, n) => from + n).map(seq => ({
      file: 'a', generation: 1, seq, turn: 1, at: '2026-01-01T00:00:00Z', kind: 'notice',
      body: { level: 'info', text: `row ${seq} ${'some words of a made-up line '.repeat((seq * 7) % 25)}` },
    }))
  let shown!: () => void
  const more = new Promise<void>(ok => (shown = ok))
  await page.route(u => u.pathname === `/api/agents/${w.id}/output`, async r => {
    const after = new URL(r.request().url()).searchParams.get('after')
    const [from, to] = after === null ? [1, opened] : [Number(after) + 1, Math.min(Number(after) + 3, all)]
    if (after !== null) await more.then(() => new Promise(ok => setTimeout(ok, 100)))
    await r.fulfill({ json: { items: rows(from, to), upto: String(to), ...(to < all ? { newer: String(to) } : {}) } })
  })
  await openAgents(page, d, i, w.id)
  await expect(block(page, opened)).toBeInViewport()
  await expect(block(page, opened)).toBeVisible()
  // The page's errors from here on: a list told of its place while the browser delivers sizes makes
  // it report a loop. Not before: WebKit reports the reads of the document replaced at sign-in.
  const errors: string[] = []
  page.on('pageerror', e => errors.push(e.message))
  shown()
  await expect(block(page, all)).toBeInViewport()
  await settled(page)
  expect(errors).toEqual([])
  // once: what the page recorded, change by change and frame by frame.
  const { last, room, read } = await page.evaluate(() => {
    const w = window as unknown as { last: number[]; room: number[]; read: number[] }
    return { last: w.last, room: w.room, read: w.read }
  })
  expect(last.length).toBeGreaterThan(10)
  expect(last, 'the last row drawn never goes back').toEqual([...last].sort((a, b) => a - b))
  // The frames were read all along: with the rows it opened with, at most of the additions, and at the end.
  expect(read).toContain(opened)
  expect(read.filter(seq => seq > opened && seq < all).length, `frames read with ${JSON.stringify(read)}`).toBeGreaterThan(10)
  expect(read.at(-1)).toBe(all)
  expect(room, 'the room below the last row, in px, of each frame that showed any').toEqual([])
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('the output is first drawn at its end and reads no page above until the reader goes up', async ({ page, d }) => {
  // The places in the list of its first drawing's rows (the list's indexes: a row it draws only
  // to measure one holds its first block at the place it is going to).
  await page.addInitScript(() => {
    new MutationObserver((_, o) => {
      const rows = [...document.querySelectorAll<HTMLElement>('[data-output-list] [data-index]')]
      if (rows.length === 0) return
      ;(window as unknown as { first: string[] }).first = rows.map(r => r.dataset.index!)
      o.disconnect()
    }).observe(document, { subtree: true, childList: true })
  })
  const i = await intentOf(d, 13)
  const w = (await i.live()).find(a => a.name === 'worker-1')!
  const all = (await d.api.get<{ items: { seq: number; kind: string }[] }>(`/api/agents/${w.id}/output?limit=500`)).items
  // More rows than a page: there is a page above the one it opens with.
  await smallPages(page, 30)
  expect(all.length).toBeGreaterThan(30)
  const before: string[] = []
  page.on('request', r => r.url().includes(`/api/agents/${w.id}/output`) && new URL(r.url()).searchParams.has('before') && before.push(r.url()))
  await openAgents(page, d, i, w.id)
  const shown = all.filter(x => x.kind !== 'frame' && x.kind !== 'delta')
  const seq = shown.at(-1)!.seq
  await expect(block(page, seq)).toBeVisible()
  // First drawn at its end, not at its top: so the page above is not asked for by itself.
  const place = await output(page).locator('[data-index]', { has: page.locator(`[data-seq="${seq}"]`) }).getAttribute('data-index')
  // once: what the page recorded at its first drawing.
  expect(await page.evaluate(() => (window as unknown as { first: string[] }).first)).toContain(place)
  await settled(page)
  expect(before).toEqual([])
})

test("a row's own frame, read when asked and shown as text; a row with none says so", async ({ page, d }) => {
  const i = await intentOf(d, 13)
  const w = (await i.live()).find(a => a.name === 'worker-1')!
  const all = (await d.api.get<{ items: { seq: number; kind: string; raw?: string }[] }>(`/api/agents/${w.id}/output?raw=1&limit=500`)).items
  // On `small` the frames are the rows the harness's own frames came as: an `other`, a `frame` (not drawn).
  const other = all.find(x => x.kind === 'other' && x.raw !== undefined)!
  const none = all.find(x => x.kind === 'compacted' && x.raw === undefined)!
  await openAgents(page, d, i, w.id)
  const scroller = output(page).locator('[data-virtuoso-scroller]')
  for (const [x, says] of [[other, other.raw!], [none, 'no frame of its own']] as const) {
    const row = block(page, x.seq)
    await expect.poll(async () => {
      // Toward the row, half a view at a time, until it is drawn.
      return scroller.evaluate((e, seq) => {
        e.dispatchEvent(new WheelEvent('wheel', { deltaY: -1 }))
        const b = e.querySelector(`[data-seq="${seq}"]`)
        if (b) {
          b.scrollIntoView({ block: 'center' })
          return true
        }
        const first = Number(e.querySelector('[data-seq]')?.getAttribute('data-seq'))
        e.scrollTop += (seq < first ? -1 : 1) * (e.clientHeight / 2)
        return false
      }, x.seq)
    }).toBe(true)
    await expect(row).toBeInViewport()
    await row.hover()
    await row.locator('[data-raw-ask]').click()
    await expect(row.locator('[data-raw]')).toHaveText(says)
  }
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

// A begun message is held separately from the waiting count and can still add output.
function readyForReply(a: Agent) {
  return running(a) && a.situation.row === 'idle' && a.waits?.held == null && (a.waits?.waiting ?? 0) === 0
}

const replyTest = startedTeamlead(14, readyForReply)

/** Send a backwards page on this fixture's machine socket. Nothing in either store is edited. */
async function refusedPage(d: Daemon, lead: Agent) {
  const read = (path: string, sql: string) => execFileSync('sqlite3', ['-readonly', path, sql], { encoding: 'utf8' }).trim()
  const table = read(join(d.data, 'workriver.sqlite'), 'SELECT command_table FROM machine WHERE local=1')
  const file = read(join(d.data, 'agents', lead.id, 'output.sqlite'), "SELECT value FROM meta WHERE key='file'")
  const headers = { 'content-type': 'application/json', 'x-workriver-machine': lead.machine!, 'x-workriver-command-table': table }
  return new Promise<{ status: number | undefined; reason: string }>((resolve, reject) => {
    const req = request({ socketPath: join(d.data, 'api.sock'), path: '/api/v1/output', method: 'POST', headers }, res => {
      let reason = ''
      res.setEncoding('utf8').on('data', chunk => (reason += chunk))
      res.on('error', reject).on('end', () => resolve({ status: res.statusCode, reason }))
    })
    req.on('error', reject).end(JSON.stringify({ agent: lead.id, file, generation: lead.generation, page: { Rows: { after: 1, through: 0, rows: [] } } }))
  })
}

replyTest('stopped output: a refused page adds its reason on notice, the next reply removes it', async ({ page, d, started: { i, lead } }) => {
  await page.setViewportSize({ width: 1280, height: 520 })
  await openAgents(page, d, i, lead.id)
  const list = output(page)
  const stopped = list.locator('[data-output-stopped]')
  await expect(list.locator('[data-seq]').last()).toBeInViewport()
  await expect(stopped).toHaveCount(0)
  const path = `/api/agents/${lead.id}/output`
  const reads: string[] = []
  page.on('request', r => new URL(r.url()).pathname === path && reads.push(new URL(r.url()).search))
  const refused = await refusedPage(d, lead)
  expect(refused).toEqual({ status: 400, reason: 'output page goes backwards (after 1, through 0)' })
  expect((await d.api.get(path)).stopped).toBe(refused.reason)
  await expect(stopped).toHaveText(`Further output was not sent: ${refused.reason}`)
  // The whole sentence, even when it wraps. The scroller rounds its height to pixels,
  // so a fraction of the paragraph's padding can lie just outside it at its bottom.
  await expect.poll(async () => {
    const { above, below, left, right, gap } = await stopped.evaluate(e => {
      const s = e.closest<HTMLElement>('[data-virtuoso-scroller]')!
      const view = s.getBoundingClientRect()
      const text = document.createRange()
      text.selectNodeContents(e)
      const r = text.getBoundingClientRect()
      return {
        above: r.top - Math.max(0, view.top), below: Math.min(innerHeight, view.bottom) - r.bottom,
        left: r.left - Math.max(0, view.left), right: Math.min(innerWidth, view.right) - r.right,
        gap: s.scrollHeight - s.clientHeight - s.scrollTop,
      }
    })
    // usePlace in src/next/lib/place.ts counts a gap of at most one pixel as the bottom.
    return Math.min(above, below, left, right) >= 0 && gap <= 1
  }).toBe(true)
  await expect.poll(() => stopped.evaluate(e => e.closest('[data-index]')?.nextElementSibling === null)).toBe(true)
  expect((await d.api.post('/api/chat/post', { place: `intent:${i.id}`, to: `agent:${lead.id}`, text: 'say hi, then reply' })).status).toBe(200)
  await expect(list.locator('[data-block="text"]').last().locator('[data-prose]')).toHaveText('hi')
  await expect(stopped).toHaveCount(0)
  expect((await d.api.get(path)).stopped).toBeUndefined()
  expect(reads.length).toBeGreaterThan(0)
  for (const q of reads) expect(q).toContain('after=')
})

replyTest('stopped output: the machine cannot read the output file when a reply arrives', async ({ page, d, started: { i, lead } }) => {
  await openAgents(page, d, i, lead.id)
  await expect(output(page).locator('[data-seq]').last()).toBeInViewport()
  // The sidecar has its writer open. The sender must open the file to read the reply.
  const source = join(d.data, 'agents', lead.id, 'output.sqlite')
  const mode = statSync(source).mode
  chmodSync(source, 0)
  try {
    expect((await d.api.post('/api/chat/post', { place: `intent:${i.id}`, to: `agent:${lead.id}`, text: 'another reply' })).status).toBe(200)
    await expect(output(page).locator('[data-output-stopped]')).toHaveText('Further output was not sent: the output file could not be read')
    expect((await d.api.get(`/api/agents/${lead.id}/output`)).stopped).toBe('source')
  } finally {
    // On a timeout the fixture may already have removed its copy.
    if (existsSync(source)) chmodSync(source, mode)
  }
})

replyTest("a reply comes into the open output on its notice, followed at the bottom, without reading the output again; its row's own frame read when asked", async ({ page, d, started: { i, lead } }) => {
  await openAgents(page, d, i, lead.id)
  await expect(output(page)).toBeVisible()
  const last = Number(await output(page).locator('[data-seq]').last().getAttribute('data-seq'))
  const reads: string[] = []
  page.on('request', r => r.url().includes(`/api/agents/${lead.id}/output`) && reads.push(new URL(r.url()).search))
  const posted = await d.api.post('/api/chat/post', { place: `intent:${i.id}`, to: `agent:${lead.id}`, text: 'say hi, then reply' })
  expect(posted.status).toBe(200)
  const scroller = output(page).locator('[data-virtuoso-scroller]')
  // The reply's own block, below what was there: each reply of the harness's item `o` is its turn's.
  const hi = output(page).locator('[data-block="text"]').last()
  await expect(hi.locator('[data-prose]')).toHaveText('hi')
  await expect.poll(async () => Number(await hi.getAttribute('data-seq'))).toBeGreaterThan(last)
  await expect.poll(() => scroller.evaluate(e => e.scrollHeight - e.clientHeight - e.scrollTop)).toBeLessThanOrEqual(2)
  // Each read on the notice goes on from where the list stood: none reads the last rows again.
  expect(reads.length).toBeGreaterThan(0)
  for (const q of reads) expect(q).toContain('after=')
  // The harness's own frame of the reply's message, as the service gives it, as text.
  await hi.hover()
  await hi.locator('[data-raw-ask]').click()
  await expect(hi.locator('[data-raw] [data-plain]')).toContainText('"hi"')
})

replyTest('a reply that comes while the output puts itself at its end is drawn there, in view', async ({ page, d, started: { i, lead } }) => {
  // A view lower than the output, so that its end is below its top.
  await page.setViewportSize({ width: 1280, height: 520 })
  // The output's first page is read before the reply is asked for, and given to the page once
  // the reply's turn is over (no row comes after it to move the list again), as a page that is
  // not the end: so the page reads on from it at once, in the same read. That read is answered by
  // the rows the test read since, held until the list measures its first row: the reply comes
  // while the list is putting itself at its end.
  const on = await atFirstMeasured(page, '[data-output-list]', { answer: `/api/agents/${lead.id}/output?after=` })
  type Row = { seq: number; kind?: string; body?: { text?: unknown; of?: unknown } }
  type Rows = { items: Row[]; upto: string; newer?: string }
  let asked!: (page: Rows) => void
  const firstAsked = new Promise<Rows>(ok => (asked = ok))
  let giveFirst!: () => void
  const first = new Promise<void>(ok => (giveFirst = ok))
  await page.route(
    u => u.pathname === `/api/agents/${lead.id}/output` && !u.searchParams.has('row') && !u.searchParams.has('after') && !u.searchParams.has('before'),
    async r => {
      const res = await r.fetch()
      const body = (await res.json()) as Rows
      asked(body)
      await first
      return r.fulfill({ response: res, json: { ...body, newer: body.upto } }).catch(() => {})
    },
  )
  await openAgents(page, d, i, lead.id)
  const opened = await firstAsked
  const last = opened.items[opened.items.length - 1]!.seq
  const posted = await d.api.post('/api/chat/post', { place: `intent:${i.id}`, to: `agent:${lead.id}`, text: 'say hi, then reply' })
  expect(posted.status).toBe(200)
  const said = (x: Row) => x.seq > last && (x.kind === 'message' || (x.kind === 'delta' && x.body?.of === 'message'))
  await expect.poll(async () => (await d.api.get<{ items: Row[] }>(`/api/agents/${lead.id}/output`)).items.some(said)).toBe(true)
  await until(i, 'teamlead', a => a.state === 'idle')
  const after = await d.api.get<{ items: Row[] }>(`/api/agents/${lead.id}/output?after=${encodeURIComponent(opened.upto)}`)
  // The reply's block, by its id: the first row of its text.
  const reply = after.items.find(said)!.seq
  await on.give(after)
  giveFirst()
  expect((await on.measured).held).toBe(true)
  const at = `[data-block="text"][data-seq="${reply}"]`
  await expect(output(page).locator(at)).toHaveCount(1)
  await expect(output(page).locator(`${at} [data-prose]`)).toHaveText('hi')
  // Once the list has put itself in place with that block in it: the block whole in view, the
  // view at the end of an output longer than the view.
  await positioned(page, '[data-output-list]', at)
  // once: the edges at one instant, the list at rest.
  const p = await placeOf(page, '[data-output-list]', at)
  expect(p.overflow).toBeGreaterThan(100)
  expect(p.above).toBeGreaterThanOrEqual(-0.5)
  expect(p.below).toBeGreaterThanOrEqual(-0.5)
  expect(p.gap).toBeLessThan(1)
})

test('the waiting list: "N waiting" opens it unfolded, in the order of handling, no place numbers; take back a waiting message of yours', async ({ page, d }) => {
  const i = await intentOf(d, 13)
  await workersStopped(d, i)
  // The teamlead in its "hold" turn, which runs until stopped: what is posted to it waits, and its sidecar takes a message back.
  const lead = await until(i, 'teamlead', a => a.situation.row === 'working')
  const before = (await d.api.get<{ items: { first_line: string }[] }>(`/api/agents/${lead.id}/waiting`)).items.length
  for (const text of ['first of mine', 'second of mine']) expect((await d.api.post('/api/chat/post', { place: `intent:${i.id}`, to: `agent:${lead.id}`, text })).status).toBe(200)
  await openAgents(page, d, i)
  await line(page, lead.id).locator('[data-act="waiting"]').click()
  await expect(page).toHaveURL(new RegExp(`agent=${lead.id}`))
  const list = page.locator('[data-waiting-list]')
  await expect(list.locator('li')).toHaveCount(before + 2)
  const mine = list.locator('li').filter({ hasText: 'of mine' })
  await expect(mine.nth(0)).toContainText('message')
  await expect(mine.nth(0)).toContainText('you')
  await expect(mine.nth(0)).toContainText('first of mine')
  await expect(mine.nth(1)).toContainText('second of mine')
  await expect(list).not.toContainText(/1st|#1/)
  await mine.nth(0).locator('[data-act="takeBack"]').click()
  await expect(list.locator('li')).toHaveCount(before + 1)
  await expect(mine).toHaveCount(1)
  await expect(mine).toContainText('second of mine')
})

/** Message `m` marked in the right column, in the thread `root`, with the output of `agent` still in the middle. */
async function openedBeside(page: Page, agent: string, root: string, m: string) {
  await expect(page.locator(`aside [data-message="${m}"][data-at]`)).toBeVisible()
  await expect(page).toHaveURL(new RegExp(`view=agents&agent=${agent}&thread=${root}#m-${m}$`))
  await expect(page.locator(`[data-output="${agent}"]`)).toBeVisible()
}

const threadOf = async (d: Daemon, intent: string, no: number) => {
  const { items } = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/intents/${intent}/tasks`)
  return (await d.api.get<{ task: { thread_root: string } }>(`/api/tasks/${items.find(t => t.no === no)!.id}`)).task.thread_root
}

/** Posts to `agent` in the thread of task `no`: the message and that thread. */
async function postInTask(d: Daemon, intent: string, no: number, agent: string, text: string) {
  const root = await threadOf(d, intent, no)
  const sent = await d.api.post<{ message: { id: string } }>('/api/chat/post', { place: `intent:${intent}`, root, to: `agent:${agent}`, text })
  expect(sent.status).toBe(200)
  return { root, m: sent.body.message.id }
}

runningLeadTest("a waiting message in a task's thread opens there, beside the output", async ({ page, d, started: { i } }) => {
  // Its turn runs until stopped: what is posted to it waits.
  const lead = await until(i, 'teamlead', a => a.situation.row === 'working')
  const { root, m } = await postInTask(d, i.id, 2, lead.id, 'in the thread of a task')
  // Room for the row's words beside its "take back".
  await page.setViewportSize({ width: 1600, height: 900 })
  await openAgents(page, d, i)
  await line(page, lead.id).locator('[data-act="waiting"]').click()
  await page.locator(`[data-wait-of="${m}"] button`).first().click()
  await openedBeside(page, lead.id, root, m)
})

replyTest("the message a prompt came from opens in its task's thread, beside the output", async ({ page, d, started: { i, lead } }) => {
  const { root, m } = await postInTask(d, i.id, 2, lead.id, 'say hi, then reply')
  await openAgents(page, d, i, lead.id)
  await page.locator(`[data-output-list] [data-message-link="${m}"]`).click()
  await openedBeside(page, lead.id, root, m)
})

test("the message an agent is held at opens in its task's thread, beside the output", async ({ page, d }) => {
  const i = await intentOf(d, 13)
  const held = await until(i, 'worker-2', a => a.waits?.held != null)
  await openAgents(page, d, i, held.id)
  await page.locator('[data-state-block] [data-act="heldLink"]').click()
  await openedBeside(page, held.id, await threadOf(d, i.id, 11), held.waits!.held!.message)
})

test('narrow, a message asked for in "work" and not read when another part is picked does not open; asked for again, its conversation is shown', async ({ page, d }) => {
  const i = await intentOf(d, 13)
  const agent = await until(i, 'worker-2', a => a.waits?.held != null)
  const m = agent.waits!.held!.message
  await page.setViewportSize({ width: 800, height: 900 })
  await signIn(page, d)
  await page.goto(`${d.origin}/p/${i.project}/i/${i.id}?view=agents&agent=${agent.id}`)
  const [projects, work, conversation] = [0, 1, 2].map(k => page.locator('[data-width="narrow"] > nav button').nth(k))
  const link = page.locator('[data-state-block] [data-act="heldLink"]')
  await work!.click()
  let letGo!: () => void
  const held = new Promise<void>(ok => (letGo = ok))
  await page.route(`**/api/messages/${m}`, async r => (await held, r.continue()))
  const asked = page.waitForRequest(`**/api/messages/${m}`)
  await link.click()
  await asked
  await projects!.click()
  const root = await threadOf(d, i.id, 11)
  const read = page.waitForResponse(r => r.url().endsWith(`/api/messages/${m}`))
  letGo()
  await (await read).finished()
  // The read of the thread's first message, were it to follow, and the move after it.
  await page.waitForTimeout(500)
  await expect(projects!).toHaveAttribute('aria-current', 'page')
  await expect(page).toHaveURL(new RegExp(`view=agents&agent=${agent.id}$`))
  await work!.click()
  await link.click()
  await expect(conversation!).toHaveAttribute('aria-current', 'page')
  await expect(page.locator(`[data-message="${m}"][data-at]`)).toBeVisible()
  await expect(page).toHaveURL(new RegExp(`view=agents&agent=${agent.id}&thread=${root}#m-${m}$`))
})

const processTest = startedTeamlead(14, running).extend({ seeded: processSeed })

processTest('only the list with the unreadable part is marked incomplete', async ({ page, d, started: { i, lead } }) => {
  const other = await intentOf(d, 13)
  const peer = await until(other, 'teamlead', running)
  const note = 'This list is not complete: some of what was looked at could not be read.'
  const file = join(d.data, 'agents', lead.id, 'launch.json')
  const mode = statSync(file).mode
  // Make one read fail while both agents run on this machine.
  chmodSync(file, 0)
  try {
    await openAgents(page, d, i, lead.id)
    const list = page.locator('[data-processes]')
    await expect(list).toContainText(lead.id)
    await expect(list.getByText(note)).toHaveCount(1)
    await page.goto(`${d.origin}/p/${other.project}/i/${other.id}?view=agents&agent=${peer.id}`)
    await expect(page.locator(`[data-output="${peer.id}"] [data-processes] li`).first()).toBeVisible()
    // once: with the processes drawn, it is not among them.
    expect(await list.getByText(note).count()).toBe(0)
    await page.goto(`${d.origin}/machines`)
    const machine = page.locator('[data-machine-processes]')
    await expect(machine.locator('[data-sentence]')).toBeVisible()
    await expect(machine.locator(`[data-agent="${lead.id}"]`)).toContainText(note)
    await expect(machine.locator(`[data-agent="${peer.id}"]`)).toBeVisible()
    await expect(machine.locator('[data-group="agents"]').getByText(note)).toHaveCount(1)
  } finally {
    chmodSync(file, mode)
  }
})

processTest('the process buttons stay above the waiting row and in place as it comes and goes', async ({ page, d, started: { i } }) => {
  const lead = await until(i, 'teamlead', readyForReply)
  const post = async (text: string) => expect((await d.api.post('/api/chat/post', { place: `intent:${i.id}`, to: `agent:${lead.id}`, text })).status).toBe(200)
  // Hold the turn open so the next message waits until we stop it.
  await post('hold')
  await until(i, 'teamlead', a => a.situation.row === 'working' && a.waits?.waiting === 0)
  await openAgents(page, d, i, lead.id)
  const waiting = page.locator('[data-waiting-list]')
  const processes = page.locator('[data-processes]')
  const buttons = () => processes.locator('button').evaluateAll(bs => bs.map(b => {
    const { x, y } = b.getBoundingClientRect()
    return { x, y }
  }))
  await expect(processes.locator('[data-read-again]')).toBeVisible()
  await expect(processes.locator('[data-act="sweep"]')).toBeVisible()
  await expect(waiting).toHaveCount(0)
  const before = await buttons()
  await post('next')
  await expect(waiting).toBeVisible()
  const during = await buttons()
  const apart = await page.evaluate(() => {
    const box = (of: string) => document.querySelector(of)!.getBoundingClientRect()
    return box('[data-waiting-list]').top - box('[data-processes]').bottom
  })
  await line(page, lead.id).locator('[data-act="stop"]').click()
  await expect(waiting).toHaveCount(0)
  const after = await buttons()
  // once: the places at one instant each, compared.
  expect(during).toEqual(before)
  // once: as above.
  expect(after).toEqual(before)
  // once: two boxes of one moment.
  expect(apart).toBeGreaterThanOrEqual(0)
})

processTest('processes: read when the output opens and by "read again", each listed with its end; the end asked once with the list shown, swept, each with its word', async ({ page, d, started: { i, lead } }) => {
  // What the page was answered, read by read: the page draws that, whatever runs meanwhile.
  type Listed = { machine: string; pid: number; start: number }
  const answer = () => page.waitForResponse(r => new URL(r.url()).pathname === `/api/agents/${lead.id}/processes`)
  const json = async (r: Promise<import('@playwright/test').Response>) => {
    const got = await r
    expect(got.status()).toBe(200)
    return ((await got.json()) as { items: Listed[] }).items
  }
  const opened = answer()
  await openAgents(page, d, i, lead.id)
  const first = await json(opened)
  expect(first.length).toBeGreaterThan(0)
  const procs = page.locator('[data-processes]')
  await expect(procs.locator('li')).toHaveCount(first.length)
  const read = answer()
  await procs.locator('[data-read-again]').click()
  const shown = await json(read)
  await expect(procs.locator('li')).toHaveCount(shown.length)
  for (const p of shown) await expect(procs.locator(`li[data-pid="${p.pid}"]`)).toHaveCount(1)
  await expect(procs.locator('[data-act="sweep"]')).toHaveText(shown.length === 1 ? 'End this one' : `End these ${shown.length}`)
  await procs.locator('[data-act="sweep"]').click()
  const dialog = page.getByRole('dialog')
  await expect(dialog.locator('li')).toHaveCount(shown.length)
  const sent = page.waitForRequest(r => r.method() === 'POST' && r.url().endsWith('/sweep'))
  await dialog.getByRole('button', { name: 'End them' }).click()
  const request = await sent
  expect(shown.every(p => p.machine === lead.machine)).toBe(true)
  expect(new URL(request.url()).pathname).toBe(`/api/machines/${lead.machine}/sweep`)
  expect(request.postDataJSON()).toEqual({ processes: shown })
  await expect(dialog).toHaveCount(0)
  for (const p of shown) await expect(procs.locator(`li[data-pid="${p.pid}"] [data-said]`)).toHaveText(/^(ended|still running|could not be checked: not signalled)$/)
})

test("rows 1 to 3 and 5, and the name of one with a previous run's leftovers, open the output, where its processes are", async ({ page, d }) => {
  const i = await intentOf(d, 13)
  const [a, b, c] = (await i.live()).filter(x => x.role === 'worker')
  await page.route('**/api/agents?*', r =>
    rewrite(r, body => {
      for (const x of body.items) {
        if (x.id === a!.id) Object.assign(x, { state: 'closed', situation: { row: 'closed_running', running: 2 } })
        if (x.id === b!.id) Object.assign(x, { state: 'closing', situation: { row: 'close_unanswered' } })
        if (x.id === c!.id) x.leftovers = 3
      }
    }),
  )
  await openAgents(page, d, i)
  // Row 5 is a closed agent's: among the closed ones, folded.
  await page.locator('[data-closed-fold]').click()
  await line(page, a!.id).locator('[data-act="endProcesses"]').click()
  await expect(page).toHaveURL(new RegExp(`agent=${a!.id}`))
  await line(page, b!.id).locator('[data-act="endProcesses"]').click()
  await expect(page).toHaveURL(new RegExp(`agent=${b!.id}`))
  await line(page, c!.id).locator('[data-pick]').click()
  await expect(page).toHaveURL(new RegExp(`agent=${c!.id}`))
  await expect(page.locator(`[data-output="${c!.id}"]`)).toBeVisible()
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

// No other notice helps it: the agent is idle again before the tab is shown.
replyTest('rows stored while the tab was hidden are read once it is shown, though the first request gets no answer', async ({ page, d, started: { i, lead } }) => {
  await openAgents(page, d, i, lead.id)
  await expect(output(page).locator('[data-seq]').last()).toBeInViewport()
  await settled(page)
  const stored = async () => (await d.api.get<{ items: { seq: number }[] }>(`/api/agents/${lead.id}/output`)).items.at(-1)!.seq
  const before = await stored()
  await visibility(page, 'hidden')
  expect((await d.api.post('/api/chat/post', { place: `intent:${i.id}`, to: `agent:${lead.id}`, text: 'say hi, then reply' })).status).toBe(200)
  await expect.poll(stored).toBeGreaterThan(before)
  await until(i, 'teamlead', readyForReply)
  const forward: (string | null)[] = []
  await page.route(u => u.pathname === `/api/agents/${lead.id}/output` && u.searchParams.has('after'), r => {
    forward.push(new URL(r.request().url()).searchParams.get('after'))
    return forward.length === 1 ? r.abort() : r.continue()
  })
  await visibility(page, 'visible')
  const reply = output(page).locator('[data-block="text"]').last()
  await expect(reply.locator('[data-prose]')).toHaveText('hi')
  await expect.poll(async () => Number(await reply.getAttribute('data-seq'))).toBeGreaterThan(before)
  // The forward read was cut, and made again from the same position: not a list read anew.
  expect(forward.length).toBeGreaterThan(1)
  expect(forward[1]).toBe(forward[0])
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

replyTest('the output holds its bottom when drawn blocks grow, and the next rows come into view', async ({ page, d, started: { i, lead } }) => {
  await openAgents(page, d, i, lead.id)
  // An empty scroller also has a zero gap. Grow only rows already drawn.
  await expect(output(page).locator('[data-seq]').last()).toBeInViewport()
  const scroller = output(page).locator('[data-virtuoso-scroller]')
  await expect.poll(() => scroller.evaluate(e => e.scrollHeight - e.clientHeight - e.scrollTop)).toBeLessThanOrEqual(2)
  const seen = await output(page).locator('[data-seq]').evaluateAll(bs => bs.map(b => b.getAttribute('data-seq')))
  // The blocks drawn grow after they were measured, with nobody moving the view.
  await page.addStyleTag({ content: '[data-output-list] [data-block] { padding-bottom: 120px }' })
  expect((await d.api.post('/api/chat/post', { place: `intent:${i.id}`, to: `agent:${lead.id}`, text: 'grow, then reply' })).status).toBe(200)
  // The reply's own block: one not drawn before, with its text.
  const reply = output(page).locator(`[data-block="text"]${seen.map(q => `:not([data-seq="${q}"])`).join('')}`)
  await expect(reply.locator('[data-prose]')).toHaveText('hi')
  await expect(reply).toBeInViewport()
  await expect.poll(() => scroller.evaluate(e => e.scrollHeight - e.clientHeight - e.scrollTop)).toBeLessThanOrEqual(2)
})

test.describe('older data', () => {
  test.use({ seeded: { profile: 'small', options: { older: true } } })

  test('the pause follows the view until removal, a refused file belongs to one agent', async ({ page, d }) => {
    const id = lostWorker(d.data)
    const { agent } = await d.api.get(`/api/agents/${id}`)
    const paused = page.locator('[data-connection="older"] [role="status"]')
    const proof = 'This data is older than what machines have applied: lab-1 started an agent this data does not have. Work assignments are paused, but you can still read everything.'
    const reason = "this agent's file is older than what was stored from it"
    await openAgents(page, d, { project: agent.project, id: agent.intent })
    await expect(paused).toHaveText(proof)
    await expect(page.locator('li[data-agent]').nth(1)).toBeVisible()
    await expect(line(page, id)).toContainText(reason)
    await expect(page.locator('li[data-agent]').filter({ hasText: reason })).toHaveCount(1)
    await page.goto(`${d.origin}/machines`)
    await expect(page.locator('[data-machines]')).toBeVisible()
    await expect(paused).toHaveText(proof)
    const lab = page.locator(`[data-machine-card="${agent.machine}"]`)
    await expect(lab).toContainText('lab-1')
    await lab.getByRole('button', { name: 'Settings of lab-1' }).click()
    await page.getByRole('button', { name: 'Remove', exact: true }).click()
    await page.getByRole('dialog').getByRole('button', { name: 'Remove', exact: true }).click()
    await expect(lab).toContainText('removed')
    await expect(paused).toHaveCount(0)
  })
})

// The fixed seed sends no startup output notices. Let the real stream connect
// once the list is in place: its first event makes every open view catch up.
async function history(page: Page, d: Daemon) {
  const i = await intentOf(d, 13)
  const closed = await d.api.get<{ items: Agent[] }>(`/api/agents?project=${i.project}&intent=${i.id}&state=closed`)
  const w = closed.items.find(a => a.name === 'worker-1')!
  let connect!: () => void
  const ready = new Promise<void>(ok => (connect = ok))
  await page.route('**/api/changes', async route => {
    await ready
    await route.continue()
  })
  return { i, w, connect }
}

const notes = (file: string, generation: number, from: number, count: number) =>
  Array.from({ length: count }, (_, n) => ({
    file, generation, seq: from + n, turn: 1, at: 'then', kind: 'notice',
    body: { level: 'info', text: `notice ${file}-${generation}-${from + n}` },
  }))

fixedTest('one_history inserts late rows above the reader and opens each first row by its own source', async ({ page, d }) => {
  const { i, w, connect } = await history(page, d)
  const path = `/api/agents/${w.id}/output`
  const a = notes('aaa', 1, 1, 30)
  const b = notes('bbb', 2, 1, 80)
  const late = notes('aaa', 1, 31, 35)
  await page.route(url => url.pathname === path, async route => {
    const query = new URL(route.request().url()).searchParams
    const seq = query.get('row')
    if (seq) {
      const file = query.get('file')
      const generation = Number(query.get('generation'))
      const source = [...a, ...b].find(x => x.generation === generation && x.file === file && x.seq === Number(seq))
      await route.fulfill({ json: { item: { ...source, raw: source?.body.text + ' original' } } })
    } else if (query.has('after')) {
      const insert = query.get('after') === 'first'
      await route.fulfill({ json: { items: insert ? late : [], upto: 'caught' } })
    } else {
      await route.fulfill({ json: { items: [...a, ...b], upto: 'first' } })
    }
  })
  await openAgents(page, d, i, w.id)
  const list = output(page)
  await expect(list).toHaveAttribute('data-count', '110')
  const scroller = list.locator('[data-virtuoso-scroller]')
  await expect.poll(() => scroller.evaluate(e => e.scrollHeight - e.scrollTop - e.clientHeight)).toBeLessThanOrEqual(2)
  const up = (fraction: number) => scroller.evaluate((e, f) => {
    e.dispatchEvent(new WheelEvent('wheel', { deltaY: -1 }))
    e.scrollTop = e.scrollHeight * f
  }, fraction)
  const at = '[data-file="bbb"][data-generation="2"][data-seq="34"]'
  await expect.poll(async () => {
    await up(0.55)
    return scroller.evaluate(async (e, at) => {
      const top = e.scrollTop
      for (let n = 0; n < 3; n++) await new Promise(r => requestAnimationFrame(r))
      return e.scrollTop === top && e.querySelector(at) !== null
    }, at)
  }).toBe(true)
  // The processes above the list and the connection bar can move the
  // whole list. Measure against its scroller once the row is placed.
  const top = async () => {
    await positioned(page, '[data-output-list]', at)
    await expect(list.locator(at)).toBeInViewport()
    return (await placeOf(page, '[data-output-list]', at)).above
  }
  const before = await top()
  connect()
  await expect(list).toHaveAttribute('data-count', '145')
  // once: `top` measures when the list is at rest.
  expect(Math.abs(await top() - before)).toBeLessThanOrEqual(2)
  for (const [file, fraction] of [['bbb', 0.43], ['aaa', 0]] as const) {
    await up(fraction)
    const row = list.locator(`[data-file="${file}"][data-seq="1"]`)
    await expect(row).toBeInViewport()
    await row.hover()
    await row.locator('[data-raw-ask]').click()
    await expect(row.locator('[data-raw]')).toHaveText(`notice ${file}-${file === 'aaa' ? 1 : 2}-1 original`)
  }
})

fixedTest('one_history leaves late rows above unread pages in place until the reader reaches them', async ({ page, d }) => {
  const { i, w, connect } = await history(page, d)
  const late = notes('a', 1, 61, 40)
  const all = [...notes('a', 1, 1, 60), ...late, ...notes('b', 2, 1, 100), ...notes('c', 3, 1, 200)]
  await page.route(url => url.pathname === `/api/agents/${w.id}/output`, async route => {
    const q = new URL(route.request().url()).searchParams
    if (q.has('after')) {
      // The end marker makes receipt of this reply visible before we scroll.
      const items = q.get('after') === 'first' ? late : []
      await route.fulfill({ json: { items, upto: 'caught', stopped: 'source' } })
    } else {
      const end = Number(q.get('before') ?? all.length)
      const start = end - 80
      await route.fulfill({ json: { items: all.slice(start, end), older: start ? String(start) : undefined, upto: 'first' } })
    }
  })
  await openAgents(page, d, i, w.id)
  const list = output(page)
  await expect(list.locator('[data-generation="3"][data-seq="200"]')).toBeVisible()
  connect()
  await expect(list.locator('[data-output-stopped]')).toBeVisible()
  // Start 1's 61-100 must not appear just above start 3's 121.
  // once: with the stop said; not that they go again.
  expect(await list.getAttribute('data-count')).toBe('80')
  const scroller = list.locator('[data-virtuoso-scroller]')
  await expect.poll(async () => {
    await scroller.evaluate(e => {
      e.dispatchEvent(new WheelEvent('wheel', { deltaY: -1 }))
      e.scrollTop = 0
    })
    return list.locator('[data-generation="1"][data-seq="1"]').count()
  }).toBe(1)
  await expect(list).toHaveAttribute('data-count', '400')
})
