// What happens to work on a second machine when its link, its own service or the data service
// goes and comes back: seen on the page, and in the two directories.
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync } from 'node:fs'
import { join } from 'node:path'
import type { Agent, Needs } from '../src/next/api/wire'
import { rows } from '../perf/twoTrace'
import { choose, expect, test as base } from './fixtures'
import { local, registered, SECOND, teams, views, type Lead } from './pair'
import { Clock, Link, Second } from './second'
import { endAgents, type Daemon } from './daemon'
import type { Locator, Page } from '@playwright/test'

const test = base.extend<{ mini: Second; link: Link }>({
  seeded: { profile: 'empty', options: { apart: true, edit: registered } },
  mini: async ({ keep, d }, use) => {
    await use(await keep(async () => new Second(d, SECOND), m => m.end()))
  },
  link: async ({ keep, mini }, use) => {
    await use(await keep(async () => new Link(mini), l => l.end()))
  },
})
test.setTimeout(150_000)

const agent = async (d: Daemon, id: string) => (await d.api.get<{ agent: Agent }>(`/api/agents/${id}`)).agent
const needs = (d: Daemon) => d.api.get<Needs>('/api/needs')
const message = (page: Page, text: string): Locator => page.locator('[data-conversation-list] [data-author="user"]').filter({ hasText: text })
const say = async (page: Page, text: string) => {
  await page.locator('[data-box]').fill(text)
  await page.locator('[data-box]').press('ControlOrMeta+Enter')
  await expect(message(page, text)).toBeVisible()
}
/** Idle there, and the data service has every row of its file, each once. */
const whole = async (d: Daemon, m: Second, lead: Lead) => {
  await expect.poll(async () => (await agent(d, lead.id)).state).toBe('idle')
  await expect.poll(() => { const r = rows(m.data, d.data, lead.id); return r.own.length - r.copied.length }).toBe(0)
  const { own, copied } = rows(m.data, d.data, lead.id)
  expect(copied).toEqual(own)
  return own.length
}

test('the link is cut: an answer and a message wait, the user is told after two minutes, and both arrive once', async ({ page, d, mini, link }) => {
  await mini.connect()
  const [lead] = await teams(d, [SECOND])
  const { write, output } = await views(page, d, lead!)
  await say(write, 'please ask')
  await expect.poll(async () => (await needs(d)).approvals.length).toBe(1)
  const { approval } = (await needs(d)).approvals[0]!
  const clock = new Clock(d, [])
  await clock.pass(0)
  link.cut()
  await mini.is(false)
  await expect.poll(async () => (await mini.row()).heard_at_ms).toBe(clock.at)

  const word = 'trace' + '0'.repeat(32)
  // The user answers and writes on. Neither can reach it.
  await output.goto(`${d.origin}/p/${lead!.project}?right=needs#m-${approval.card}`)
  await write.goto(`${d.origin}/p/${lead!.project}/i/${lead!.intent}#m-${approval.card}`)
  await write.locator(`[data-message="${approval.card}"]`).getByRole('button', { name: 'accept', exact: true }).click()
  await expect(write.locator(`[data-message="${approval.card}"] [data-options]`)).toHaveCount(0)
  await say(write, word)
  await expect(message(write, word).locator('[data-state]')).toContainText('mini cut off')
  const during = rows(mini.data, d.data, lead!.id).own
  expect(during.some(r => String(r).includes('answered'))).toBe(false)

  // Two minutes less a millisecond says nothing; then it says what waits.
  const told = output.locator('[data-row="cut_off"]')
  await clock.pass(119_999)
  expect((await needs(d)).cut_off).toEqual([])
  await clock.pass(1)
  await expect(output.locator('[data-fresh]').or(told).first()).toBeVisible()
  if (await output.locator('[data-fresh]').isVisible()) await output.locator('[data-fresh]').click()
  await expect(told).toContainText('mini')

  link.restore()
  await mini.is(true)
  await expect(told).toContainText('no longer waits')
  await expect(message(write, word).locator('[data-state]')).toContainText('took effect')
  await whole(d, mini, lead!)
  const { own } = rows(mini.data, d.data, lead!.id)
  expect(own.filter(r => String(r).includes('"text":"answered ')).length).toBe(1)
  expect(own.filter(r => String(r).includes(`"text":"${word}"`)).length).toBe(1)
  // Its harness ran through it all.
  expect((await agent(d, lead!.id)).generation).toBe(1)
})

test('its service stops, then the data service restarts: what waited is done, processes are ended, the manager moves there', async ({ page, d, mini }) => {
  await mini.connect()
  const here = await local(d)
  const [lead] = await teams(d, [SECOND])
  const { write, output } = await views(page, d, lead!)
  await say(write, 'trace' + '0'.repeat(32))
  // Before it has reached the machine, the lead is idle too, with no row to copy.
  await expect(message(write, '0'.repeat(32)).locator('[data-state]')).toContainText('took effect')
  await whole(d, mini, lead!)

  await mini.leave()
  await say(write, 'trace' + '1'.repeat(32))
  await expect(message(write, '1'.repeat(32)).locator('[data-state]')).toContainText('mini cut off')
  await mini.connect()
  await expect(message(write, '1'.repeat(32)).locator('[data-state]')).toContainText('took effect')
  await expect.poll(async () => (await agent(d, lead!.id)).generation).toBe(2)
  await whole(d, mini, lead!)

  // The data service alone: the open page and both machines find it again; no agent starts anew.
  await d.bounce(async () => { await expect(write.locator('[data-connection="lost"]')).toBeVisible() })
  await mini.is(true)
  await expect.poll(async () => (await d.api.get(`/api/machines`)).items.find((m: { id: string }) => m.id === here).connected).toBe(true)
  await expect(write.locator('[data-connection="connected"]')).toBeVisible()
  await say(write, 'trace' + '2'.repeat(32))
  await expect(message(write, '2'.repeat(32)).locator('[data-state]')).toContainText('took effect')
  expect((await agent(d, lead!.id)).generation).toBe(2)
  await whole(d, mini, lead!)
  for (const n of ['1', '2']) expect(rows(mini.data, d.data, lead!.id).copied.filter(r => String(r).includes(`"text":"trace${n.repeat(32)}"`)).length).toBe(1)

  // The sweep, from the page: its processes there are ended, and only there.
  const processes = output.locator('[data-processes]')
  await output.reload() // Read on opening alone.
  await expect(processes).toBeVisible()
  const { items } = await d.api.get<{ items: { pid: number }[] }>(`/api/agents/${lead!.id}/processes`)
  const pid = JSON.parse(readFileSync(join(mini.data, 'agents', lead!.id, 'harness.json'), 'utf8')).pid
  expect(items.map(p => p.pid)).toContain(pid)
  await expect(processes.locator('li')).toHaveCount(items.length)
  await processes.locator('[data-act="sweep"]').click()
  await output.getByRole('dialog').getByRole('button', { name: 'End them' }).click()
  // The harness can go by itself once its sidecar is ended: not signalled then, and gone.
  for (const p of items) await expect(processes.locator(`li[data-pid="${p.pid}"] [data-said]`)).toHaveText(/^(ended|could not be checked: not signalled)$/)
  const runs = (pid: number) => { try { return process.kill(pid, 0) } catch { return false } }
  await expect.poll(() => items.filter(p => runs(p.pid))).toEqual([])

  // The manager, closed by the user, goes to the second machine.
  const project = `/api/projects/${lead!.project}`
  const manager = async () => (await d.api.get<{ manager: Agent }>(project)).manager
  const first = await manager()
  expect(existsSync(join(d.machineAt, 'agents', first.id, 'launch.json'))).toBe(true)
  await write.goto(`${d.origin}/p/${lead!.project}?view=manager`)
  await write.locator('main [data-act="close"]').first().click()
  await write.getByRole('dialog').getByRole('button', { name: 'Close it', exact: true }).click()
  await expect.poll(async () => (await manager()).state).toBe('closed')
  await write.getByRole('button', { name: 'Project menu' }).click()
  await write.getByRole('button', { name: 'Project settings' }).click()
  await write.getByRole('button', { name: 'Change machine' }).click()
  const move = write.getByRole('dialog', { name: 'Manager’s machine' })
  await choose(move, write, 'Machine', 'mini')
  await expect(move).toContainText('The manager will start on mini with a new conversation. It keeps its place and its tasks and does not remember what was said.')
  await move.getByRole('button', { name: 'Move manager' }).click()
  await expect(move).toBeHidden()
  await write.keyboard.press('Escape')
  await write.locator('[data-level="two"] [data-manager-line]').getByRole('button', { name: 'Start again' }).click()
  await expect.poll(async () => { const m = await manager(); return [m.id, m.machine, m.state, m.generation] }).toEqual([first.id, SECOND, 'idle', first.generation + 1])
  const launch = (dir: string) => JSON.parse(readFileSync(join(dir, 'agents', first.id, 'launch.json'), 'utf8'))
  expect(launch(mini.data).generation).toBe(first.generation + 1)
  expect(launch(d.machineAt).generation).toBe(first.generation)
})

test('data older than the machine’s work pauses new work; removing the machine lifts it', async ({ page, d, mini }) => {
  await mini.connect()
  const here = await local(d)
  const [home] = await teams(d, [here])
  const { write } = await views(page, d, home!)
  const old = join(d.dir, 'old')
  const files = ['workriver.sqlite', 'output.sqlite']
  const copy = (from: string, to: string) => {
    for (const f of files) for (const end of ['', '-wal', '-shm']) {
      rmSync(join(to, f + end), { force: true })
      if (existsSync(join(from, f + end))) cpSync(join(from, f + end), join(to, f + end))
    }
  }
  await d.bounce(() => { mkdirSync(old, { mode: 0o700 }); copy(d.data, old) })
  await mini.is(true)
  const made = await d.api.post(`/api/projects/${home!.project}/intents`, { title: 'after the copy', goal: 'there' })
  const intent = made.body.intent.id
  expect((await d.api.post(`/api/intents/${intent}/delegate`, { machine: SECOND })).status).toBe(200)
  await expect.poll(async () => (await d.api.get(`/api/agents?project=${home!.project}&intent=${intent}&state=live`)).items[0]?.state).toBe('idle')

  await d.bounce(() => copy(old, d.data))
  const bar = write.locator('[data-connection="older"]')
  await expect(bar).toContainText('mini started an agent this data does not have')
  await expect(bar).toContainText('Work assignments are paused')
  // A message is refused, not lost: what was typed stays the user's.
  const refused = await d.api.post('/api/chat/post', { place: `intent:${home!.intent}`, to: 'teamlead', text: 'reply' })
  expect(refused.status).toBe(503)

  const machines = await page.context().newPage()
  await machines.goto(`${d.origin}/machines/${SECOND}`)
  await machines.locator(`[data-machine-card="${SECOND}"]`).getByRole('button', { name: 'Settings of mini' }).click()
  await machines.getByRole('button', { name: 'Remove', exact: true }).click()
  await machines.getByRole('dialog', { name: 'Remove mini' }).getByRole('button', { name: 'Remove', exact: true }).click()
  await expect(machines.locator(`[data-machine-card="${SECOND}"]`)).toContainText('This machine was removed.')
  await expect(bar).toHaveCount(0)
  await say(write, 'trace' + '0'.repeat(32))
  await expect(message(write, '0'.repeat(32)).locator('[data-state]')).toContainText('took effect')
  await endAgents(mini.data)
})
