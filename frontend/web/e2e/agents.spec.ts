// An intent's agents (page.md 5.3, 21.7's P5): the list and each line by 5.3's table, the
// user's acts on a line, what waits, the output and its rows, processes. On `small`, whose
// agents are fake-harness scripts with real sidecars; the user's messages to them are posted
// through the API, the user's own acts are clicks and keys on the page.
import type { Page } from '@playwright/test'
import { project, signIn, type Daemon } from './daemon'
import { expect, settled, test } from './fixtures'

interface Agent {
  id: string
  name: string
  role: string
  state: string
  turn: number | null
  generation: number
  situation: { row: number }
  waits?: { held: { message: string } | null; waiting: number }
}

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
  await expect(page.locator('[data-agents] [data-placeholder]')).toHaveCount(0)
}

const line = (page: Page, id: string) => page.locator(`li[data-agent="${id}"]`)

test('the list: the teamlead first, then the workers by name, each with its role, start number and the row the service decided', async ({ page, d }) => {
  const i = await intentOf(d, 13)
  await openAgents(page, d, i)
  await settled(page)
  const agents = await i.live()
  const lead = agents.find(a => a.role === 'teamlead')!
  const workers = agents.filter(a => a.role === 'worker').sort((x, y) => x.name.localeCompare(y.name))
  await expect(page.locator('[data-live] > li')).toHaveCount(agents.length)
  expect(await page.locator('[data-live] > li').evaluateAll(ls => ls.map(l => l.getAttribute('data-agent')))).toEqual([lead.id, ...workers.map(w => w.id)])
  for (const a of agents) {
    await expect(line(page, a.id)).toHaveAttribute('data-row', String(a.situation.row))
    await expect(line(page, a.id).locator('[data-start]')).toHaveText(`start ${a.generation}`)
  }
  await expect(line(page, lead.id)).toContainText('teamlead')
  // Rows 12 and 12a: the state as last stated, the harness that cannot be used beside it.
  const quota = agents.find(a => a.name === 'worker-out-3')!
  await expect(line(page, quota.id).locator('[data-says]')).toContainText('stopped')
  await expect(line(page, quota.id).locator('[data-beside]')).toContainText('waiting for quota, since')
  await expect(line(page, agents.find(a => a.name === 'worker-out-1')!.id).locator('[data-beside]')).toContainText('its sign-in expired, since')
})

test('what waits under a line: held at an unconfirmed message, "may be stuck" past 30 s; a stop that ended with its reason', async ({ page, d }) => {
  const i13 = await intentOf(d, 13)
  await openAgents(page, d, i13)
  const held = (await i13.live()).find(a => a.name === 'worker-2')!
  await expect(line(page, held.id).locator('[data-held]')).toContainText(/held at an unconfirmed message for \d+/)
  // Begun long before the seed's end: past 30 s, the orange hint, on the line (decision 149).
  await expect(line(page, held.id).locator('[data-stuck]')).toHaveText('may be stuck: stop its turn or close it')
  const i14 = await intentOf(d, 14)
  await openAgents(page, d, i14)
  const stopped = (await i14.live()).find(a => a.name === 'worker-1')!
  await expect(line(page, stopped.id).locator('[data-order="stop"]')).toHaveText('your stop of turn 3: not delivered: that turn has ended')
})

test('the closed agents are folded, read only when unfolded, each closed by whom; a blind worker with its task', async ({ page, d }) => {
  const p = await project(d, 'harbor')
  const closedOnes = (await d.api.get<{ items: (Agent & { intent: string; blind: string | null })[] }>(`/api/agents?project=${p.id}&state=closed`)).items
  const reviewer = closedOnes.find(a => a.blind !== null)!
  const i = { project: p.id, id: reviewer.intent }
  const reads: string[] = []
  page.on('request', r => r.url().includes('state=closed') && reads.push(r.url()))
  await openAgents(page, d, i)
  await settled(page)
  expect(reads, 'not read while folded').toEqual([])
  await page.locator('[data-closed-fold]').click()
  await expect(page.locator('[data-closed] > li').first()).toBeVisible()
  expect(reads).toHaveLength(1)
  const mine = closedOnes.filter(a => a.intent === reviewer.intent)
  await expect(page.locator('[data-closed-fold]')).toHaveText(`closed (${mine.length})`)
  await expect(line(page, reviewer.id).locator('[data-says]')).toHaveText('closed by workriver')
  await expect(line(page, reviewer.id)).toContainText('blind worker')
  await expect(line(page, reviewer.id).locator('[data-blind]')).toContainText(/blind(made for i\d+#\d+|delivered; kept for questions until its teamlead closes it)/)
  await expect(line(page, reviewer.id)).toContainText('it stays closed')
})

test('a line shows its facts on hover and on focus, and its id is copied', async ({ page, d, context }) => {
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
  if (test.info().project.name === 'chromium') {
    await context.grantPermissions(['clipboard-read', 'clipboard-write'])
    await line(page, w.id).hover()
    await line(page, w.id).getByRole('button', { name: 'copy id' }).click()
    expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(w.id)
  }
})
