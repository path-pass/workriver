// The page signed in on a daemon of its own, per test.
import { readFileSync, writeFileSync } from 'node:fs'
import { basename, join } from 'node:path'
import { stripVTControlCharacters } from 'node:util'
import { test as base, expect, type Locator, type Page, type Route } from '@playwright/test'
import type { Agent, Audience, Machines, MessageOne, ProjectLine, ProjectRules } from '../src/next/api/wire'
import { daemon, forward, live, project, signIn, type Daemon, type Forward, type Options, type Profile } from './daemon'
import { attachInputs, watchInputs } from './inputState'

const setupBudget = { timeout: 60_000 }

export const test = base.extend<{
  d: Daemon
  second: Daemon
  net: Forward
  seeded: { profile: Profile; options: Options }
  keep: <T>(start: (signal: AbortSignal) => Promise<T>, stop: (value: T) => Promise<void>) => Promise<T>
}, { pendingStops: Set<Promise<void>> }>({
  // An interrupt can leave test teardown running. Wait for it before the worker exits.
  pendingStops: [
    async ({}, use) => {
      const pending = new Set<Promise<void>>()
      await use(pending)
      await Promise.all(pending)
    },
    { scope: 'worker', ...setupBudget },
  ],
  context: async ({ context }, use, info) => {
    await context.addInitScript(watchInputs)
    await use(context)
    await attachInputs(context, info)
  },
  seeded: [{ profile: 'small', options: {} }, { option: true }],
  // An automatic fixture outlives the context and its failure snapshot in any
  // argument order. Keep even a pending start: a fixture that times out before
  // use() gets no teardown. A rejected start handles its own cleanup and error.
  keep: [
    async ({ pendingStops }, use) => {
      const resources = new AsyncDisposableStack()
      const teardown = new AbortController()
      await use((start, stop) => resources.adopt(start(teardown.signal), pending => pending.then(stop, () => {})))
      teardown.abort()
      const done = resources.disposeAsync()
      pendingStops.add(done)
      try {
        await done
      } finally {
        pendingStops.delete(done)
      }
    },
    { auto: true, ...setupBudget },
  ],
  d: [
    async ({ keep, seeded }, use) => {
      await use(await keep(signal => browserDaemon(seeded.profile, { ...seeded.options, signal }), d => d.stop()))
    },
    setupBudget,
  ],
  second: [
    async ({ keep }, use) => {
      await use(await keep(signal => browserDaemon('demo', { signal }), d => d.stop()))
    },
    setupBudget,
  ],
  net: [
    async ({ keep, d }, use) => {
      await use(await keep(() => forward(d), net => net.close()))
    },
    setupBudget,
  ],
})
export { expect }

// Only the launch poll gets Bounds.launch (120 s) plus 5 s to observe its result.
const launchBudget = { timeout: 120_000 + 5_000 }

export function launchTest<T>(prepare: (args: { page: Page; d: Daemon }) => Promise<() => Promise<T>>) {
  return test.extend<{ waitForLaunch: () => Promise<T>; started: T }>({
    waitForLaunch: async ({ page, d }, use) => {
      await use(await prepare({ page, d }))
    },
    started: [
      async ({ waitForLaunch }, use) => {
        await use(await waitForLaunch())
      },
      launchBudget,
    ],
  })
}

export const stopManagers = `update agent set state='stopped', start_error='fixture',
  launch_try=(select start_try from project where project.id=agent.project_id) where role='manager';`

// Both endpoints scan this machine's processes. Only two of this machine's teamleads start.
// Each changes the grouping key at most twice, from stopped to starting and, on failure,
// back to stopped with start_error, which X10 does not retry. Each fence can change twice
// in its existing directory, first to an error if launch.json is missing beside a marked
// record, then to the new generation. At most four changes of each kind fall short of the
// five tries in Agents::processes and read_processes respectively.
// Stopped workers still show their expired sign-ins on the machine card.
export const processSeed = {
  profile: 'small',
  options: {
    edit: `${stopManagers}
    update agent set state='stopped' where role<>'manager' and state<>'closed';
    update agent set start_error='fixture' where role='teamlead' and state='stopped'
      and intent_id not in (select id from intent where no in (13,14) and project_id=(select id from project where title='harbor'));`,
  },
} as const

// No startup notices while a test counts requests, nor one a minute after an agent stopped. Keep
// closed agents as seeded, close the remaining workers and leads, and leave managers waiting for
// a manual restart.
export const fixedAgents = `
    update agent set state='closed', closed_generation=generation, close_outcome='{"ended":[],"alive":[],"unverifiable":[]}' where role<>'manager' and not (closed_generation is generation and close_outcome is not null);
    ${stopManagers}`
export const fixedTest = test.extend({ seeded: { profile: 'small', options: { edit: fixedAgents } } })

/** Generation one can already say idle in the seed, before the daemon recovers it. */
function restarted(a: Agent) {
  if (a.start_error !== null) throw new Error(JSON.stringify(a.start_error))
  return a.generation > 1
}

export function running(a: Agent) {
  return restarted(a) && (a.situation.row === 'idle' || a.situation.row === 'working')
}

/** Idle, with nothing on its way to it. */
const free = (a: Agent) => a.state === 'idle' && a.waits?.held == null && (a.waits?.waiting ?? 0) === 0

/**
 * An intent of harbor's whose teamlead is idle with nothing waiting for it, once the daemon has
 * started it again (`small`: each live intent has one): a message sent to it is the first in
 * line, not behind what the seed left for it. `line`: the intent's first, for a task it adds.
 * `intent`: the one it is to lead.
 */
export async function idleTeamlead(d: Daemon, intent?: string) {
  const harbor = await project(d, 'harbor')
  let lead: Agent | undefined
  await expect
    .poll(async () => {
      const agents = await d.api.get<{ items: Agent[] }>(`/api/agents?project=${harbor.id}&state=live`)
      lead = agents.items.find(a => a.role === 'teamlead' && (intent === undefined || a.intent === intent) && running(a) && free(a))
      return lead !== undefined
    })
    .toBe(true)
  const { lines } = await d.api.get<{ lines: { id: string }[] }>(`/api/intents/${lead!.intent}`)
  return { project: harbor.id, intent: lead!.intent!, lead: lead!.id, line: lines[0]!.id }
}

/** The teamlead of `intent` asks the user, by its own call, and does not wait: the card's message. */
export async function asks(d: Daemon, intent: string, title: string, text = '', options = ['yes', 'no']) {
  await says(d, intent, '/api/chat/post', { place: `intent:${intent}`, text, ask: { title, options } })
  let card: string | undefined
  await expect.poll(async () => (card = (await d.api.get<{ questions: { message: string; title: string }[] }>('/api/needs')).questions.find(q => q.title === title)?.message)).toBeDefined()
  return card!
}

/** The teamlead of `intent` is told to make this call. */
export async function says(d: Daemon, intent: string, path: string, body: object) {
  expect((await d.api.post('/api/chat/post', { place: `intent:${intent}`, to: 'teamlead', text: `call POST ${path} ${JSON.stringify(body)}` })).status).toBe(200)
}

/** A gate that waits, in an intent (`of`, or any) whose teamlead does nothing by itself. */
export async function waits(d: Daemon, asks: { title?: string; [field: string]: unknown } = {}, of?: string) {
  const { project, intent, line } = await idleTeamlead(d, of)
  await workersStopped(d, { project, id: intent })
  const body = JSON.stringify({ kind: 'gate', line, subkind: 'test', title: 'try it out', text: 'Run this:\n\n```\nnpm start\n```', ...asks })
  expect((await d.api.post('/api/chat/post', { place: `intent:${intent}`, to: 'teamlead', text: `call POST /api/intents/${intent}/tasks ${body}` })).status).toBe(200)
  const made = async () => (await d.api.get<{ items: { id: string; title: string; state: string }[] }>(`/api/intents/${intent}/tasks`)).items.find(t => t.title === (asks.title ?? 'try it out'))
  await expect.poll(async () => (await made())?.state).toBe('waiting')
  return { project, intent, gate: (await made())!.id }
}

/** Has `to` ask the user in `place`, as the harness's `kind` of request; the request, and its card. */
export async function requests(d: Daemon, place: string, to: string, kind = 'file') {
  const ids = async () => (await d.api.get<{ approvals: { approval: { id: string } }[] }>('/api/needs')).approvals.map(a => a.approval.id)
  const before = await ids()
  expect((await d.api.post('/api/chat/post', { place, to, text: `please ask_${kind}` })).status).toBe(200)
  let id = ''
  await expect.poll(async () => (id = (await ids()).find(x => !before.includes(x)) ?? '')).not.toBe('')
  return { id, card: (await d.api.get<{ approval: { card: string } }>(`/api/approvals/${id}`)).approval.card }
}

/** The manager of `id` suggests `text`, after version `after` of that text. */
export async function suggest(d: Daemon, id: string, audience: Audience, after: number, text: string) {
  const ask = `call POST /api/projects/${id}/rules/propose ${JSON.stringify({ audience, after, text, why: `because of ${after + 1}` })}`
  expect((await d.api.post('/api/chat/post', { place: `project:${id}`, to: 'manager', text: ask })).status).toBe(200)
  await expect.poll(async () => (await d.api.get<ProjectRules>(`/api/projects/${id}/rules`)).items.find(r => r.audience === audience)!.suggestion?.no).toBe(after + 1)
}

export async function idleManager(d: Daemon, project: string) {
  await expect.poll(async () => {
    const { items } = await d.api.get<{ items: Agent[] }>(`/api/agents?project=${project}&state=live`)
    const manager = items.find(a => a.role === 'manager' && a.intent === null)
    return manager !== undefined && running(manager) && manager.state === 'idle'
  }).toBe(true)
}

/** The new generation and the manager's last startup message to the user are recorded together. */
export async function managersRestarted(d: Daemon, project?: string) {
  await expect.poll(async () => {
    const { items } = await d.api.get<{ items: ProjectLine[] }>('/api/projects')
    const selected = project === undefined ? items : items.filter(p => p.id === project)
    return selected.length > 0 && selected.every(p => restarted(p.manager_agent))
  }).toBe(true)
}

/** A worker stops on recovery, changing its tasks' rows and notifying its lead. */
export async function workersStopped(d: Daemon, i: { project: string; id: string }) {
  await expect.poll(async () => {
    const { items } = await d.api.get<{ items: Agent[] }>(`/api/agents?project=${i.project}&intent=${i.id}&state=live`)
    const workers = items.filter(a => a.role === 'worker')
    return workers.length > 0 && workers.every(a => a.state === 'stopped')
  }).toBe(true)
}

/** Signs in and enters the project `title` (level two). */
export async function enter(page: Page, d: Daemon, title: string, through?: Forward) {
  await signIn(page, d, through)
  await page.locator(`[data-level="one"] [data-project="${title}"] .row-main`).click()
  await expect(page.locator('[data-level="two"] h2')).toHaveText(title)
}

/** The row of intent `name` (`i3`) on level two. */
export const row = (page: Page, name: string): Locator => page.locator(`[data-level="two"] [data-intent="${name}"]`)

/** Picks an intent on level two. */
export async function pick(page: Page, name: string) {
  await row(page, name).locator('.row-main').click()
  await expect(row(page, name)).toHaveClass(/picked/)
}

/** Chooses `option` in the select labelled `label` inside `scope`. */
export async function choose(scope: Locator, page: Page, label: string | RegExp, option: string | RegExp) {
  await scope.getByLabel(label).click()
  await page.getByRole('option', { name: option }).click()
}

/** Opens a picked intent's menu and one of its actions. */
export async function act(page: Page, name: string, action: string | RegExp) {
  await row(page, name).getByRole('button', { name: new RegExp(`Actions of ${name}`) }).click()
  await page.getByRole('button', { name: action, exact: typeof action === 'string' }).click()
}

/** Presses outside the open window or popover, in the page's corner or as `press` does. Its library
 *  listens for that from a timer set as it is drawn, so that the press that opened it does not close
 *  it: a timer set after it fires after it. */
export async function pressOutside(page: Page, press = () => page.mouse.click(4, 4)) {
  await page.evaluate(() => new Promise<void>(ok => setTimeout(ok)))
  await press()
}

/** Whether the daemon's start has nothing left to do for `a`, an agent of its own machine: a worker
 *  is stopped, and a manager or teamlead is up again and has worked off what waited for it, or its
 *  start failed. What it was before the start does not count. Two kinds are up and go no further:
 *  one that has asked the user, until it is answered, and the one that is seeded a message at which
 *  the stand-in keeps its turn open, with the rest of its queue behind that. */
async function broughtBack(d: Daemon, a: Agent) {
  if (a.state === 'stopped') return a.role === 'worker' || a.start_error !== null
  if (a.state_since_ms < d.startedAt) return false
  if (a.state === 'blocked') return true
  if (a.state !== 'working' || a.waits?.held == null) return free(a)
  return / hold$/.test((await d.api.get<MessageOne>(`/api/messages/${a.waits.held.message}`)).message.text)
}

/** The start of each daemon that is known to be over: what its agents do after it is the test's. */
const over = new WeakMap<Daemon, number>()

/** The agents `d`'s start is not done with, in words. One on another machine stays as it was seeded. */
async function startsStill(d: Daemon) {
  const at = d.startedAt
  if (over.get(d) === at) return []
  const [machines, projects] = await Promise.all([d.api.get<Machines>('/api/machines'), d.api.get<{ items: ProjectLine[] }>('/api/projects')])
  const left = await Promise.all(projects.items.map(async p => {
    const { items } = await d.api.get<{ items: Agent[] }>(`/api/agents?project=${p.id}&state=live`)
    const own = items.filter(a => a.machine === machines.this)
    const back = await Promise.all(own.map(a => broughtBack(d, a)))
    return own.filter((_, n) => !back[n]).map(a => `${p.title}: ${a.name} ${a.id} is ${a.state}, start ${a.generation}, ${a.waits?.waiting ?? 0} waiting`)
  }))
  if (left.flat().length === 0) over.set(d, at)
  return left.flat()
}

/** Waits until the daemon's start is over, and then until the page has read nothing for a while.
 *  Until an agent brought back is up it makes no notice, however long that takes; then it makes
 *  many. The first call waits for what the test itself has sent an agent as well: a script that
 *  keeps its turn open until the test acts is sent after that call. */
export async function settled(page: Page) {
  await expect.poll(async () => (await Promise.all([...live].map(startsStill))).flat()).toEqual([])
  let last = Date.now()
  const on = () => (last = Date.now())
  page.on('request', on)
  await expect.poll(() => Date.now() - last).toBeGreaterThan(1500)
  page.off('request', on)
}

/** Shows or hides the tab, as the browser does when it goes to the background and back. */
export async function visibility(page: Page, state: 'hidden' | 'visible') {
  await page.evaluate(s => {
    Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => s })
    Object.defineProperty(document, 'hidden', { configurable: true, get: () => s === 'hidden' })
    document.dispatchEvent(new Event('visibilitychange'))
  }, state)
}

/** Puts another window in front of the page's, or the page's again, as its document and window are
 *  told: Playwright gives every page the focus, and keeps it there. */
export async function front(page: Page, on: boolean) {
  await page.evaluate(on => {
    document.hasFocus = () => on
    window.dispatchEvent(new Event(on ? 'focus' : 'blur'))
  }, on)
}

/**
 * Answers a GET with the service's own answer, changed by `change`. Playwright's fetch can
 * meet a keep-alive connection the service has just closed (ECONNRESET): tried again then.
 */
export async function rewrite(r: Route, change: (body: any) => void) {
  for (let tries = 1; ; tries++) {
    try {
      const res = await r.fetch()
      const body = await res.json()
      change(body)
      return await r.fulfill({ response: res, json: body })
    } catch (e) {
      if (tries >= 3 || !/ECONNRESET|socket hang up/.test(String(e))) throw e
    }
  }
}

/**
 * Watches for the list inside `scope` to have its first row. The virtual list (the output's)
 * measures it while still hidden: the library has then taken the row it puts itself at, scrolls
 * there a few frames later, and again while its rows change; it shows the list once there. The
 * conversation's list of real rows has its rows at their real sizes then, and its scroller puts
 * itself at its place before they are painted. `measured` resolves then. In
 * the page in the same moment, so that no trip to the test comes between:
 * - `send` presses the send key in that box, Ctrl+Enter (a synthetic key);
 * - `answer`: the page's first read whose address contains it is answered by the body the test
 *   gives (`give`, on the page as it is then) instead of the service, held until that moment.
 *   One handler does both, so the answer comes only once the read has come and the row is
 *   measured; `measured` says whether the read was already waiting then (`held`).
 * Set before the page is opened.
 */
export async function atFirstMeasured(
  page: Page,
  scope: string,
  act: { send: string } | { answer: string },
): Promise<{ measured: Promise<{ held: boolean }>; give(body: unknown): Promise<void> }> {
  let told!: (held: boolean) => void
  const measured = new Promise<{ held: boolean }>(ok => (told = held => ok({ held })))
  await page.exposeBinding('__firstMeasured', (_, held: boolean) => told(held))
  await page.addInitScript(
    ([scope, send, answer]) => {
      const w = window as unknown as { __firstMeasured(held: boolean): void; __give(body: unknown): void }
      let open!: () => void
      const gate = new Promise<void>(ok => (open = ok))
      let given: { body: unknown } | undefined
      let held = false
      w.__give = body => (given = { body })
      if (answer !== null) {
        const fetch = window.fetch
        window.fetch = async (...a: Parameters<typeof fetch>) => {
          const at = a[0] instanceof Request ? a[0].url : String(a[0])
          if (held || given === undefined || !at.includes(answer)) return fetch(...a)
          held = true
          await gate
          return new Response(JSON.stringify(given.body), { headers: { 'content-type': 'application/json' } })
        }
      }
      const seen = new MutationObserver(() => {
        const rows = document.querySelector<HTMLElement>(`${scope} [data-testid="virtuoso-item-list"]`)
        const virtual = rows !== null && rows.style.visibility === 'hidden' && rows.querySelector('[data-known-size]:not([data-known-size="0"])') !== null
        if (!virtual && document.querySelector(`${scope} [data-rows] [data-row]`) === null) return
        seen.disconnect()
        if (send !== null) document.querySelector(send)?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', ctrlKey: true, bubbles: true, cancelable: true }))
        const waiting = held
        open()
        w.__firstMeasured(waiting)
      })
      seen.observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ['style', 'data-known-size'] })
    },
    [scope, 'send' in act ? act.send : null, 'answer' in act ? act.answer : null] as const,
  )
  return { measured, give: body => page.evaluate(b => (window as unknown as { __give(body: unknown): void }).__give(b), body) }
}

/**
 * A key that belongs to an input method, pressed in `field`, as WebKit gives the one that confirms a
 * word: the composition is over before it (`isComposing` false), and only `keyCode` 229 tells.
 * Dispatched: Playwright cannot drive an input method.
 */
export const inputMethodKey = (field: Locator, key: string, held: { metaKey?: true; ctrlKey?: true } = {}) =>
  field.evaluate((e, init) => void e.dispatchEvent(new KeyboardEvent('keydown', { ...init, keyCode: 229, bubbles: true, cancelable: true })), { key, ...held })

/** The scroller of the list inside `scope`: the virtual list's (the output's), or the conversation's. */
const SCROLLER = (scope: string) => `${scope} [data-virtuoso-scroller], ${scope} [data-scroller]`

/**
 * Resolves once the list inside `scope` has put itself in place with `row` in it: shown (a
 * virtual list: the row measured), and the scroller's place the same over two animation frames.
 * Asked each frame.
 */
export async function positioned(page: Page, scope: string, row: string) {
  await page.waitForFunction(
    ([scope, row, scroller]) => {
      const w = window as unknown as { positions?: Record<string, number[]> }
      const seen = ((w.positions ??= {})[scope] ??= [])
      const s = document.querySelector<HTMLElement>(scroller)
      const rows = s?.querySelector<HTMLElement>('[data-testid="virtuoso-item-list"]')
      const r = s?.querySelector(row)
      const shown = rows ? rows.style.visibility !== 'hidden' && r?.closest<HTMLElement>('[data-known-size]')?.dataset.knownSize !== undefined && r.closest<HTMLElement>('[data-known-size]')!.dataset.knownSize !== '0' : true
      if (!s || !r || !shown) {
        seen.length = 0
        return false
      }
      seen.push(s.scrollTop)
      if (seen.length > 3) seen.shift()
      return seen.length === 3 && seen[0] === seen[1] && seen[1] === seen[2]
    },
    [scope, row, SCROLLER(scope)] as const,
    { polling: 'raf' },
  )
}

/** Where `row` is in the scroller of the list inside `scope`: its edges and middle against the view's, the space left below the view, and how far the rows reach past the view. */
export async function placeOf(page: Page, scope: string, row: string) {
  return page.evaluate(
    ([row, scroller]) => {
      const s = document.querySelector<HTMLElement>(scroller)!
      const r = s.querySelector<HTMLElement>(row)!.getBoundingClientRect()
      const v = s.getBoundingClientRect()
      return {
        above: r.top - v.top,
        below: v.bottom - r.bottom,
        middle: (r.top + r.bottom) / 2 - (v.top + v.bottom) / 2,
        gap: s.scrollHeight - s.clientHeight - s.scrollTop,
        overflow: s.scrollHeight - s.clientHeight,
      }
    },
    [row, SCROLLER(scope)] as const,
  )
}

// A failed start has no fixture to tear down. Read the log before its owner removes it.
export function browserDaemon(profile: Profile, options?: Options) {
  return daemon(profile, options, attachLog)
}

export async function attachLog(dir: string, failed: boolean, password?: string) {
  const info = test.info()
  if (!failed && info.status !== 'failed' && info.status !== 'timedOut') return
  const log = publicLog(readFileSync(join(dir, 'serve.log'), 'utf8'), dir, password)
  const path = info.outputPath(`${basename(dir)}-serve.log`)
  writeFileSync(path, log)
  await info.attach('serve.log', { path, contentType: 'text/plain' })
}

export function publicLog(text: string, dir: string, password?: string) {
  return stripVTControlCharacters(text)
    .replaceAll(dir, '<dir>')
    .split('\n')
    .map(line => (password && line.includes(password)) || /\$argon2|[a-f0-9]{64}|authorization:|bearer /i.test(line) ? '[redacted]' : line)
    .join('\n')
}
