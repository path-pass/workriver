// The product path with its team on a second machine, all of the user's part from the page: the
// machine is added and given its harness, the intent "fix search" goes to it, its worker asks
// before it runs the check, and the work counts only when it is in that machine's directory.
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { test as base, expect, type Locator } from '@playwright/test'
import { Case, type Story } from './fixture'

const ACCOUNT = { name: 'case', password: 'river-case-2026' }

const SEARCH: Story = {
  name: 'fix-search',
  repository: 'search',
  files: {
    'index.txt': 'the river case\nthe mill case\n',
    // Whole lines only: a word is never found.
    'search.sh': 'grep -x -F -- "$1" index.txt\n',
    'check.sh': 'found=$(sh search.sh river)\n[ "$found" = "the river case" ] && echo "found: $found" || { echo "not found"; exit 1; }\n',
  },
  title: 'fix search',
  task: 'Find a word inside a line',
  text: 'search.sh finds whole lines only. Make check.sh pass.',
  gate: 'Try the search',
  look: 'Search for a word on the branch feat/fix-search.',
  change: `printf 'grep -F -- "$1" index.txt\\n' > search.sh`,
  check: 'sh check.sh',
  asks: true,
  delivered: 'A word inside a line is found.',
  done: 'search finds a word inside a line.',
  holds: [],
}

const test = base.extend<{ c: Case }>({
  c: async ({}, use, info) => {
    const c = new Case(SEARCH, true)
    try {
      await use(c)
      if (info.status !== info.expectedStatus) for (const log of c.logs()) await info.attach(log.name, { path: log.path, contentType: 'text/plain' })
    } finally {
      await c.end()
    }
  },
})

const agentsOf = (dir: string) => (existsSync(join(dir, 'agents')) ? readdirSync(join(dir, 'agents'), { withFileTypes: true }).filter(e => e.isDirectory()).map(e => e.name) : [])
const table = (dir: string) => {
  const db = new DatabaseSync(join(dir, 'agents', 'machine.sqlite'), { readOnly: true })
  try { return db.prepare('SELECT id FROM identity').get()!.id } finally { db.close() }
}

/** What says who did the work and where: the records, and the files of the machine at `dir`. */
function evidence(c: Case, dir: string, second: string, commit: string) {
  const db = new DatabaseSync(join(c.data, 'workriver.sqlite'), { readOnly: true })
  const [worker, place] = ["SELECT id, generation, machine_id AS machine FROM agent WHERE role = 'worker'",
    'SELECT worktree, source_machine AS machine FROM line JOIN repository ON repository.id = repository_id'].map(q => db.prepare(q).get()!)
  db.close()
  const own = join(dir, 'agents', String(worker!.id))
  const there = existsSync(join(own, 'launch.json'))
  const out = there ? new DatabaseSync(join(own, 'output.sqlite'), { readOnly: true }) : null
  const said = out?.prepare("SELECT body FROM event WHERE kind = 'tool' ORDER BY seq").all().map(r => JSON.parse(String(r.body))) ?? []
  out?.close()
  return { second, commit, worker: worker!, place: place!, launch: there ? JSON.parse(readFileSync(join(own, 'launch.json'), 'utf8')) : null, said }
}

/** The commit on the main branch was made, and checked, by the worker the second machine started
 *  in the worktree on record there. The page and the repository alone cannot say so: both
 *  machines are one computer. */
function landed(e: ReturnType<typeof evidence>) {
  assert.deepEqual([e.worker.machine, e.place.machine], [e.second, e.second], 'another machine is on record')
  assert(e.launch, 'the worker did not start on the second machine')
  assert.deepEqual([e.launch.agent, e.launch.generation], [e.worker.id, e.worker.generation], 'another start of a worker')
  assert.equal(e.launch.dir, e.place.worktree, 'the worker did not start in the worktree on record')
  const result = (call: string) => String(e.said.find(x => x.call === call && x.phase === 'completed')?.output)
  const calls = e.said.filter(x => x.phase === 'started').map(x => ({ command: String(x.input.command), output: result(x.call) }))
  assert(calls.some(x => x.command.startsWith('git ') && x.output.includes(`${e.commit.slice(0, 7)}] ${SEARCH.task}`)), 'the commit on main is not the worker’s')
  assert.deepEqual(calls.filter(x => x.command === SEARCH.check).map(x => x.output), ['found: the river case\n'], 'the check was not one call with its own result')
}

test('fix search, delegated from the page, is done in the second machine’s directory', async ({ page, c }) => {
  // It has no steps with limits of their own: what does not show ends it here.
  test.setTimeout(2 * 60_000)
  const left = page.getByRole('complementary', { name: 'Projects and intents' })
  const right = page.getByRole('complementary', { name: 'Conversation and what needs you' })
  const dialog = (name: string) => page.getByRole('dialog', { name })
  const card = (name: string) => page.locator('[data-machine-card]').filter({ hasText: name })
  const message = (text: string) => right.locator('[data-message]').filter({ hasText: text })
  const choose = async (within: Locator, field: string, option: string) => {
    await within.getByRole('combobox', { name: field }).click()
    await page.getByRole('option', { name: option, exact: true }).click()
  }
  const check = () => {
    const r = spawnSync('/bin/sh', ['check.sh'], { cwd: c.notes, encoding: 'utf8' })
    return [r.status, r.stdout.trim()]
  }

  c.within(60_000)
  await c.prepare()
  await c.init()
  await c.serve()
  await c.account(ACCOUNT.name, ACCOUNT.password)
  const head = await c.git('rev-parse', 'main')
  const before = check()
  expect(before).toEqual([1, 'not found'])

  await page.addInitScript(() => {
    const w = window as unknown as { copied: string }
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async (t: string) => void (w.copied = t) } })
  })
  await page.goto(`http://127.0.0.1:${c.port}/machines`)
  await page.getByLabel('Account name').fill(ACCOUNT.name)
  await page.getByLabel('Password').fill(ACCOUNT.password)
  await page.getByRole('button', { name: 'Sign in' }).click()
  await left.getByRole('button', { name: 'Machines' }).click()

  // The second machine: its settings are in the command the page gives. Without ssh here: both run on one computer.
  await page.locator('[data-add-machine]').click()
  await page.getByRole('dialog').getByLabel('Name', { exact: true }).fill('second')
  await page.getByRole('dialog').getByLabel('The name you use there to ssh').fill('always-on')
  await page.getByRole('dialog').getByRole('button', { name: 'Add' }).click()
  await expect(page.locator('[data-made]')).toBeVisible()
  // once: the machine's id, for what follows.
  const id = (await page.locator('[data-made]').getAttribute('data-made'))!
  await page.locator('[data-made]').getByRole('button', { name: 'Copy the command that joins it' }).click()
  let text = ''
  await expect.poll(async () => (text = await page.evaluate(() => (window as unknown as { copied?: string }).copied ?? ''))).toContain(id)
  const copied = JSON.parse(/ --join '([^']*)'$/.exec(text)![1])
  // once: the text that passed above.
  expect(copied.machine_id).toBe(id)
  c.settings('b', { ...copied, machine_name: 'second', page_port: 0 })
  await c.join()
  for (const name of ['case-host', 'second']) {
    await expect(card(name)).toContainText('· connected')
    if (await card(name).getAttribute('data-open') === null) await card(name).locator('button[aria-expanded]').first().click()
    await card(name).getByRole('button', { name: 'Add harness' }).click()
    const add = dialog(`Add a harness to ${name}`)
    await add.getByRole('checkbox', { name: 'Claude Code' }).check()
    await expect(add.getByRole('textbox', { name: 'Path to Claude Code' })).toHaveValue(c.claude)
    await add.getByRole('button', { name: 'Confirm' }).click()
    await expect(card(name).getByRole('table')).toContainText('2.1.340')
  }

  await left.getByRole('button', { name: 'Add a project' }).click()
  await dialog('Add a project').getByLabel('Title').fill('Search')
  await dialog('Add a project').getByRole('button', { name: 'Add' }).click()
  await expect(left.getByRole('heading', { name: 'Search' })).toBeVisible()
  await left.getByRole('button', { name: 'Project settings' }).click()
  const settings = dialog('Settings of Search')
  await settings.getByRole('region', { name: 'Repositories' }).getByRole('button', { name: 'Add' }).click()
  const add = dialog('Add a repository')
  await add.getByRole('textbox', { name: 'Name' }).fill('search')
  await choose(add, 'Source', 'A folder on a machine')
  await choose(add, 'Machine', 'second')
  await add.getByRole('textbox', { name: 'Folder' }).fill(c.notes)
  await add.getByRole('button', { name: 'Add' }).click()
  await expect(settings.getByRole('listitem')).toContainText(`second:${c.notes}`)
  await settings.getByRole('button', { name: 'Close' }).click()

  await left.getByRole('button', { name: 'New intent' }).click()
  await dialog('New intent').getByLabel('Title').fill('fix search')
  await dialog('New intent').getByLabel('Goal').fill('A word inside a line is found.')
  await dialog('New intent').getByRole('button', { name: 'Add' }).click()
  await left.getByRole('button', { name: 'Actions of i1' }).click()
  await page.getByRole('button', { name: 'Delegate…' }).last().click()
  await choose(dialog('Delegate i1'), 'Machine', 'second')
  await dialog('Delegate i1').getByRole('button', { name: 'Delegate' }).click()
  await expect(left.locator('[data-intent="i1"] [data-machine]')).toHaveText('second')
  // Only the user ends this state. "Under way" is ended by the team's next command, and nothing
  // holds the team here: the page may never draw it.
  await expect(left.locator('[data-intent="i1"]')).toContainText('Needs you')

  // The worker asks; nothing is run until the user allows it here.
  const come = right.getByRole('button', { name: /^\d+ new$/ })
  const needs = async (kind: string) => {
    await right.getByRole('tab', { name: 'Needs you' }).click()
    const row = right.locator(`[data-row="${kind}"]`)
    await expect(come.or(row).first()).toBeVisible()
    if (await come.isVisible()) await come.click()
    await row.getByRole('button').first().click()
  }
  await needs('approval')
  const asked = right.locator('[data-card="approval"]')
  await expect(asked).toContainText('sh check.sh')
  expect(c.ran()).not.toContain('$ sh check.sh')
  await asked.getByRole('button', { name: 'accept', exact: true }).click()
  await right.getByRole('switch', { name: 'Messages between agents are shown' }).click()
  await message('delivered by').getByRole('button', { name: 'see the result' }).click()
  await expect(page.locator('[data-task-panel] [data-io="output"]')).toContainText('A word inside a line is found.')
  expect(c.ran()).toContain('$ sh check.sh\nfound: the river case')
  expect(check()).toEqual(before)

  await needs('gate')
  await page.locator('[data-task-panel] [data-gate-form]').getByRole('button', { name: 'Submit' }).click()
  await left.getByRole('button', { name: /ended \(1\)/ }).click()
  await expect(left.locator('[data-intent="i1"]')).toContainText('Done')

  // The result, where the second machine works, and which machine did it.
  expect(check()).toEqual([0, 'found: the river case'])
  expect(await c.git('log', '--format=%s', `${head}..main`)).toBe(SEARCH.task)
  const [a, b] = [agentsOf(c.machine('a')), agentsOf(c.machine('b'))]
  expect([a.length, b.length]).toEqual([1, 2])
  const db = new DatabaseSync(join(c.data, 'workriver.sqlite'), { readOnly: true })
  const [ran, machines] = [db.prepare('SELECT id, role, machine_id AS machine FROM agent ORDER BY role').all(), db.prepare('SELECT id, command_table AS t FROM machine').all()]
  db.close()
  for (const x of ran) {
    const there = x.role !== 'manager'
    expect((there ? b : a).includes(String(x.id)), `${x.role} ran on ${there ? 'the second' : 'the first'} machine`).toBe(true)
    expect(x.machine === id).toBe(there)
  }
  expect(machines.find(m => m.id === id)!.t).toBe(table(c.machine('b')))
  expect(machines.find(m => m.id !== id)!.t).toBe(table(c.machine('a')))
  expect(c.ran().split('$ sh check.sh\n').length).toBe(2)
  const good = evidence(c, c.machine('b'), id, await c.git('rev-parse', 'main'))
  landed(good)
  // The second machine's directory swapped for the first's, or its worker started elsewhere: the
  // page, the result and the records stay as they are, and it counts for nothing.
  expect(() => landed(evidence(c, c.machine('a'), id, good.commit))).toThrow('did not start on the second machine')
  expect(() => landed({ ...good, launch: { ...good.launch, dir: c.notes } })).toThrow('not start in the worktree on record')
  expect(readFileSync(join(c.notes, 'search.sh'), 'utf8')).toBe('grep -F -- "$1" index.txt\n')
})
