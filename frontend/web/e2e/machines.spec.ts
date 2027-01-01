// The machines (page.md 6.2): one card per machine, this one open; its harnesses with an
// expired sign-in as the service groups it; its load read every 15 s while open; its processes
// and output files with the one sentence; the parts of a machine cut off or never connected say so,
// never an empty list; "+ machine" (W7) shows the id the page made, and "remove" asks once.
import { spawn } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import type { Page } from '@playwright/test'
import type { HarnessAnswer } from '../src/next/api/wire'
import { expect, fixedTest, processSeed, test } from './fixtures'
import { BINARY, endChild, hold, signIn, type Daemon } from './daemon'

interface Machine {
  id: string
  name: string
  state: string
  version: string | null
  connected: boolean
  harnesses: { harness: string }[]
  sign_in: { harness: string; since_ms: number; agents: number }[]
}

const machines = (d: Daemon) => d.api.get<{ items: Machine[]; this: string }>('/api/machines')

async function open(page: Page, d: Daemon, at = '/machines') {
  await signIn(page, d)
  await page.goto(`${d.origin}${at}`)
  await expect(page.locator('[data-machines]')).toBeVisible()
}

fixedTest('an unowned read failure is shown with the leftovers', async ({ page, d }) => {
  // A held instance lock with no identifiable holder and no corresponding agent row.
  const id = randomUUID()
  const dir = join(d.data, 'agents', id)
  mkdirSync(dir, { recursive: true, mode: 0o700 })
  const lock = await hold(join(dir, 'lock'))
  try {
    await open(page, d)
    const list = page.locator('[data-machine-processes]')
    await expect(list).toContainText(id)
    const note = 'This list is not complete: some of what was looked at could not be read.'
    await expect(list.getByText(note)).toHaveCount(1)
    await expect(list.locator('[data-group="leftovers"]').getByText(note)).toHaveCount(1)
  } finally {
    await lock.release()
  }
})

// Two real machine services on one computer. Their home filesystems
// have different paths even when their CPU and memory readings agree.
fixedTest('read_the_right_machine shows the two services and a cut on the open card', async ({ page, d }) => {
  const first = (await machines(d)).this
  const id = randomUUID()
  const name = 'second'
  const made = await d.api.post('/api/machines', { id, name })
  expect(made.status).toBe(200)
  const data = join(d.dir, 'second')
  const home = join(d.dir, 'second-home')
  for (const dir of [data, home]) mkdirSync(dir, { mode: 0o700 })
  writeFileSync(join(data, 'workriver.json'), JSON.stringify({
    machine_id: id, machine_name: name, socket: join(d.data, 'api.sock'), page_port: 0,
  }), { mode: 0o600 })
  const machine = spawn(BINARY, ['machine', '--data', data, '--port', '0'], {
    env: { HOME: home, PATH: process.env.PATH, TMPDIR: process.env.TMPDIR },
    stdio: 'ignore',
  })
  try {
    await expect.poll(async () => (await machines(d)).items.find(x => x.id === id)?.connected).toBe(true)
    for (const target of [first, id]) {
      await expect.poll(async () => {
        const load = await d.api.get<{ samples: unknown[] }>(`/api/machines/${target}/load`)
        return load.samples.length
      }).toBeGreaterThan(0)
    }
    await open(page, d)
    const here = page.locator(`[data-machine-card="${first}"]`)
    await expect(here.locator('[data-load-chart]')).toBeVisible()
    await expect(here.locator('[data-disk]').first()).toHaveAttribute('data-disk', join(d.dir, 'home'))
    const there = page.locator(`[data-machine-card="${id}"]`)
    await there.locator('button[aria-expanded]').first().click()
    await expect(there.locator('[data-disk]').first()).toHaveAttribute('data-disk', home)
    await expect(there.locator('[data-files]')).toBeVisible()
    await expect(there.locator('[data-group="agents"]')).toBeVisible()
  } finally {
    await endChild(machine)
  }
  const card = page.locator(`[data-machine-card="${id}"]`)
  await expect(card.locator('[data-load]')).toContainText('The machine is cut off.')
  await expect(card.locator('[data-machine-processes]')).toContainText('The machine is cut off.')
  // What was read before stays, in its place, and cannot be acted on.
  await expect(card.locator('[data-act="readAgain"]')).toBeVisible()
  for (const box of await card.locator('[data-machine-processes] input').all()) await expect(box).toBeDisabled()
})

const processTest = test.extend({ seeded: processSeed })

processTest("this machine's card opens first: its harnesses, an expired sign-in, its load, processes and files", async ({ page, d }) => {
  const m = await machines(d)
  const here = m.items.find(x => x.id === m.this)!
  await open(page, d)
  await expect(page.locator('[data-machine-card]')).toHaveCount(m.items.length)
  const card = page.locator(`[data-machine-card="${here.id}"]`)
  await expect(card).toHaveAttribute('data-open', '')
  await expect(page.locator('[data-machine-card][data-open]')).toHaveCount(1)
  // The harness table, one row per harness the service answered.
  await expect(card.locator('[data-harness]')).toHaveCount(here.harnesses.length)
  // The seed's two workers whose sign-in expired, on their harness's row.
  expect(here.sign_in.length, 'the seed has an expired sign-in here').toBeGreaterThan(0)
  for (const s of here.sign_in) await expect(card.locator(`[data-harness="${s.harness}"] [data-sign-in]`)).toContainText(`sign-in expired since`)
  await expect(card.locator(`[data-harness="${here.sign_in[0].harness}"] [data-sign-in]`)).toContainText(`${here.sign_in[0].agents} agent`)
  // Load: the hour's lines and the newest numbers.
  await expect(card.locator('[data-load-chart]')).toBeVisible()
  await expect(card.locator('[data-load-now]')).toContainText('CPU')
  // Processes in two groups, the one sentence under them; the output files' total. The read
  // looks at every process of the machine: a loaded machine takes seconds.
  await expect(card.locator('[data-group="agents"]')).toBeVisible()
  await expect(card.locator('[data-group="leftovers"]')).toBeVisible()
  await expect(card.locator('[data-sentence]')).toHaveText(
    'A process whose environment the system does not show is not listed here. Anything else an agent left running can be ended by hand or by restarting the machine.',
  )
  await expect(card.locator('[data-files] h3')).toContainText('in all')
  // The fixture waits for the local service to bind before returning.
  expect(here.connected).toBe(true)
  expect(here.version).toBeTruthy()
  await expect(card.locator('[data-machine-head] p').first()).toHaveText(`Machine service ${here.version} · connected`)
})

// Count at fetch time in the document. Only the load interval is under test control.
// A fresh timer means the response body has been read and the card scheduled its next read.
async function openWithLoadClock(page: Page, d: Daemon, machine: string) {
  await signIn(page, d)
  await page.addInitScript(path => {
    const browser: Window = window
    const fetch = browser.fetch.bind(browser)
    const later = browser.setTimeout.bind(browser)
    const cancel = browser.clearTimeout.bind(browser)
    const timers = new Map<number, () => void>()
    let id = 0
    let loads = 0
    let processes = 0
    browser.fetch = (input, init) => {
      const url = new URL(input instanceof Request ? input.url : String(input), location.href)
      if (url.pathname === path + '/load') loads++
      if (url.pathname === path + '/processes') processes++
      return fetch(input, init)
    }
    browser.setTimeout = (fn, delay, ...args) => {
      if (delay !== 15_000 || typeof fn !== 'function') return later(fn, delay, ...args)
      timers.set(--id, () => fn(...args))
      return id
    }
    browser.clearTimeout = handle => {
      if (handle === undefined || !timers.delete(handle)) cancel(handle)
    }
    Object.assign(window, {
      loadClock(tick: boolean) {
        if (tick) {
          const pending = [...timers.values()]
          timers.clear()
          for (const run of pending) run()
        }
        return { loads, processes, timers: timers.size }
      },
    })
  }, `/api/machines/${machine}`)
  await page.goto(`${d.origin}/machines/${machine}`)
  type Clock = { loadClock(tick: boolean): { loads: number; processes: number; timers: number } }
  return (tick = false) => page.evaluate(t => (window as unknown as Clock).loadClock(t), tick)
}

fixedTest('visible_load reads once on open and after 15 s, never once folded', async ({ page, d }) => {
  const m = await machines(d)
  const other = m.items.find(x => x.id !== m.this)!
  const clock = await openWithLoadClock(page, d, m.this)
  await expect(page.locator('[data-load-chart]').or(page.getByText('No reading yet.'))).toBeVisible()
  await expect(page.locator('[data-machine-processes]')).toBeVisible()
  expect(await clock()).toEqual({ loads: 1, processes: 1, timers: 1 })
  const read = page.waitForResponse(r => new URL(r.url()).pathname === `/api/machines/${m.this}/load`)
  expect(await clock(true)).toMatchObject({ loads: 2, processes: 1 })
  expect((await read).status()).toBe(200)
  await expect.poll(() => clock()).toEqual({ loads: 2, processes: 1, timers: 1 })
  // Another card opened: this one folds, and its load is read no more.
  await page.locator(`[data-machine-card="${other.id}"] button[aria-expanded]`).first().click()
  await expect(page.locator(`[data-machine-card="${m.this}"]`)).not.toHaveAttribute('data-open', '')
  await expect(page.locator(`[data-machine-card="${other.id}"] [data-load]`)).toContainText('The machine has not connected yet.')
  expect(await clock()).toEqual({ loads: 2, processes: 1, timers: 1 })
  expect(await clock(true)).toMatchObject({ loads: 2, processes: 1 })
})

fixedTest('a machine never connected says so, never an empty list', async ({ page, d }) => {
  const m = await machines(d)
  const other = m.items.find(x => x.id !== m.this)!
  const clock = await openWithLoadClock(page, d, other.id)
  const card = page.locator(`[data-machine-card="${other.id}"]`)
  await expect(card).toHaveAttribute('data-open', '')
  const words = 'The machine has not connected yet.'
  await expect(card.locator('[data-load]')).toContainText(words)
  await expect(card.locator('[data-machine-processes]')).toContainText(words)
  await expect(card.locator('[data-group="agents"]')).toHaveCount(0)
  expect(await clock()).toEqual({ loads: 1, processes: 1, timers: 1 })
  const next = page.waitForResponse(r => new URL(r.url()).pathname === `/api/machines/${other.id}/load`)
  expect(await clock(true)).toMatchObject({ loads: 2, processes: 1 })
  expect((await next).status()).toBe(422)
  await expect.poll(() => clock()).toEqual({ loads: 2, processes: 1, timers: 1 })
})

test('W7: a machine added shows the id the page made; removed, asked once', async ({ page, d }) => {
  const m0 = await machines(d)
  await open(page, d)
  await page.locator('[data-add-machine]').click()
  const dialog = page.getByRole('dialog')
  await dialog.getByLabel('Name', { exact: true }).fill('far')
  await dialog.getByLabel('The name you use there to ssh').fill('always-on')
  await dialog.getByRole('button', { name: 'Add' }).click()
  const made = page.locator('[data-made]')
  await expect(made).toBeVisible()
  let id = ''
  await expect.poll(async () => (id = (await made.getAttribute('data-made'))!)).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/)
  expect((await machines(d)).items.find(x => x.id === id)).toMatchObject({ name: 'far', state: 'active' })
  // Remove from its "⋯": asked once, then removed.
  const card = page.locator(`[data-machine-card="${id}"]`)
  await card.getByRole('button', { name: 'Settings of far' }).click()
  await page.getByRole('button', { name: 'Remove', exact: true }).click()
  const ask = page.getByRole('dialog', { name: 'Remove far' })
  // It says what happens to the machine's work (services.md 6.5).
  await expect(ask).toContainText('Its agents will be marked closed and pending starts will fail.')
  await ask.getByRole('button', { name: 'Remove', exact: true }).click()
  await expect.poll(async () => (await machines(d)).items.find(x => x.id === id)?.state).toBe('removed')
  await expect(card).toContainText('This machine was removed.')
  // Its card stays and opens; nothing is read from it any more.
  await card.locator('button[aria-expanded]').first().click()
  await expect(card).toHaveAttribute('data-open', '')
  await expect(card.locator('[data-harnesses], [data-load], [data-machine-processes]')).toHaveCount(0)
  // This machine's own card offers no remove.
  const here = page.locator(`[data-machine-card="${(await machines(d)).this}"]`)
  await here.getByRole('button', { name: /^Settings of / }).click()
  await expect(page.getByRole('dialog').getByRole('button', { name: 'Copy machine ID and socket path' })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Remove', exact: true })).toHaveCount(0)
  // And the service refuses it, whatever a browser sends (services.md 10).
  const r = await d.api.post(`/api/machines/${(await machines(d)).this}/remove`, {})
  expect([r.status, (r.body as { refused: { code: string } }).refused.code]).toEqual([422, 'projects.machine_here'])
  expect((await machines(d)).items.find(x => x.id === (m0.this))?.state).toBe('active')
})

processTest('W30 on a card: pick one, "end" asks once with it, sends exactly it, and it gets its word', async ({ page, d }) => {
  const m = await machines(d)
  type Listed = { machine: string; pid: number; start: number; listed: string }
  // M1 is earlier than the two processes the two sweeps below need.
  const path = `/api/machines/${m.this}/processes`
  await expect.poll(async () => {
    const { items } = await d.api.get<{ items: Listed[] }>(path)
    return items.filter(p => p.listed === 'generation').length
  }).toBeGreaterThanOrEqual(2)
  const answered = page.waitForResponse(r => new URL(r.url()).pathname === path)
  await open(page, d)
  const items = ((await (await answered).json()) as { items: Listed[] }).items
  const one = items.find(p => p.listed === 'generation')!
  expect(one, "the seed's agents run here").toBeTruthy()
  const card = page.locator(`[data-machine-card="${m.this}"]`)
  await card.getByLabel(`Pick process ${one.pid}`).check()
  await expect(card.locator('[data-act="sweep"]')).toHaveText('End this one')
  await card.locator('[data-act="sweep"]').click()
  const dialog = page.getByRole('dialog')
  await expect(dialog.locator('li')).toHaveCount(1)
  const sent = page.waitForRequest(r => r.method() === 'POST' && r.url().endsWith('/sweep'))
  await dialog.getByRole('button', { name: 'End them' }).click()
  const request = await sent
  expect(new URL(request.url()).pathname).toBe(`/api/machines/${m.this}/sweep`)
  expect(one.machine).toBe(m.this)
  expect(request.postDataJSON()).toEqual({ processes: [one] })
  await expect(dialog).toHaveCount(0)
  const word = /^(ended|still running|could not be checked: not signalled)$/
  await expect(card.locator(`[data-group] li[data-pid="${one.pid}"] [data-said]`)).toHaveText(word)
  // A second sweep, of another, gets its own words in turn.
  const two = items.find(p => p.listed === 'generation' && p.pid !== one.pid)!
  await card.getByLabel(`Pick process ${two.pid}`).check()
  await card.locator('[data-act="sweep"]').click()
  await page.getByRole('dialog').getByRole('button', { name: 'End them' }).click()
  await expect(card.locator(`[data-group] li[data-pid="${two.pid}"] [data-said]`)).toHaveText(word)
})

test.describe('W33', () => {
  test.use({ seeded: { profile: 'empty', options: { edit: 'DELETE FROM machine_harness', programs: true } } })

  test('only confirmation records the checked paths, and a changed version needs a new confirmation', async ({ page, d }) => {
    const bin = join(d.dir, 'home/bin')
    const program = (name: string, version: string) => writeFileSync(join(bin, name), `#!/bin/sh\necho '${version}'\n`, { mode: 0o700 })
    program('claude', '2.1.340 (Claude Code)')
    await open(page, d)
    const card = page.locator('[data-machine-card][data-open]')
    const add = card.locator('[data-add-harness]')
    const dialog = page.getByRole('dialog')
    const confirm = dialog.locator('[data-confirm]')
    const tick = (name: string) => dialog.getByRole('checkbox', { name })
    // Read its own answer before checking the dialog: a previous version can
    // still be visible, and a refusal or unexpected reason is already final.
    const within = { timeout: 30_000 + 5_000 } // wire::SILENCE (30 s) + 5 s to see the response.
    const check = async (act: () => Promise<void>, ...expected: string[]) => {
      const [response] = await Promise.all([
        page.waitForResponse(r => r.request().method() === 'POST' && r.url().endsWith('/harnesses'), within),
        act(),
      ])
      expect(response.status()).toBe(200)
      const answer: HarnessAnswer = await response.json()
      expect(answer === 'added' ? ['added'] : answer.programs.map(p => p.reason ?? p.version)).toEqual(expected)
    }
    const claude = () => check(() => tick('Claude Code').check(), '2.1.340')
    await add.click()
    await claude()
    await expect(dialog).toContainText('2.1.340')
    await expect(tick('Codex')).not.toBeChecked()
    await expect(confirm).toBeEnabled()
    await dialog.locator('[data-cancel]').click()
    await expect(dialog).toHaveCount(0)
    expect((await machines(d)).items[0].harnesses).toEqual([])
    await add.click()
    await claude()
    await expect(dialog).toContainText('2.1.340')
    await check(() => tick('Codex').check(), '2.1.340', 'not_found')
    await expect(dialog.locator('[data-reason="not_found"]')).toBeVisible()
    await expect(confirm).toBeDisabled()
    const other = join(bin, 'other codex')
    program('other codex', 'codex-cli 0.174.0')
    await dialog.locator('[data-path="codex"]').fill(other)
    await check(() => dialog.locator('[data-check]').click(), '2.1.340', '0.174.0')
    await expect(dialog).toContainText('0.174.0')
    program('claude', '2.1.341 (Claude Code)')
    await check(() => confirm.click(), '2.1.341', '0.174.0')
    await expect(dialog).toContainText('2.1.341')
    expect((await machines(d)).items[0].harnesses).toEqual([])
    await check(() => confirm.click(), 'added')
    await expect(dialog).toHaveCount(0)
    await expect(card.locator('[data-harness="claude"]')).toContainText('2.1.341')
    await expect(card.locator('[data-harness="codex"] [data-path]')).toHaveAttribute('data-path', other)
  })
})

fixedTest('the open settings menu follows its machine card', async ({ page, d }) => {
  await page.setViewportSize({ width: 1680, height: 1800 })
  const m = await machines(d)
  const holdRead = async (part: string) => {
    let release!: () => void
    const held = new Promise<void>(resolve => (release = resolve))
    await page.route(`**/api/machines/${m.this}/${part}`, async route => {
      await held
      await route.continue()
    })
    return release
  }
  const load = await holdRead('load')
  const processes = await holdRead('processes')
  await open(page, d)
  const next = page.locator(`[data-machine-card="${m.this}"] + [data-machine-card]`)
  await next.getByRole('button', { name: /^Settings of / }).click()
  const menu = page.getByRole('dialog')
  await expect(menu).toBeInViewport()
  await menu.evaluate(async el => {
    await document.fonts.ready
    await Promise.all(el.getAnimations().map(a => a.finished))
  })
  const position = () => menu.evaluate(el => {
    const b = document.querySelector(`[aria-controls="${el.id}"]`)!.getBoundingClientRect()
    const p = el.getBoundingClientRect()
    return { x: b.x, y: b.y, gap: [p.top - b.bottom, p.right - b.right] }
  })
  const start = await position()
  const follows = () => expect.poll(async () => (await position()).gap).toEqual(start.gap)
  // What is read of the open card above moves neither the next card nor its menu (page.md 6.2).
  const still = () => expect.poll(position).toEqual(start)
  load()
  await expect(page.locator('[data-load-chart]')).toBeVisible()
  await still()
  processes()
  await expect(page.locator('[data-files] h3')).toContainText('in all')
  await still()
  // The user's own act moves the card, and the menu with it.
  await page.setViewportSize({ width: 1280, height: 1800 })
  await expect.poll(async () => (await position()).x).toBeLessThan(start.x)
  await follows()
})
