// The product path with its team on a second machine, all of the user's part from the page: the
// machine is added and given its harness, the intent "fix search" goes to it, its worker asks
// before it runs the check, and the work counts only when it is in that machine's directory.
// Then the code of two machines (docs/design/next/machines.md 5, page.md 5.1b and 5.2): a team on
// each commits to its own clone of one repository, and the page shows both through a new commit
// under the reader, a cut, a merge, a clone made anew and the machine's removal.
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { existsSync, readdirSync, readFileSync, rmSync } from 'node:fs'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { test as base, expect, type Locator, type Page } from '@playwright/test'
import { settled } from '../e2e/fixtures'
import { moved, places } from '../e2e/still'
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

/** Two intents, "Here" and "There", in one repository both machines clone from its address. */
const COPIES: Story = {
  repository: 'notes',
  remote: 'ssh://case@always-on.invalid/notes.git',
  files: { 'notes.txt': 'one\n' },
  title: 'Notes',
  task: 'Add first.txt',
  text: 'Add the files the user names, a commit each.',
  gate: 'Read the files',
  look: 'Pass when each file is there.',
  change: 'git branch --show-current > first.txt && git add first.txt',
  check: 'grep -c . first.txt',
  asks: false,
  led: true,
  delivered: 'The files are there.',
  done: 'the files are on main.',
  holds: ['W2'],
}

const test = base.extend<{ story: Story; c: Case }>({
  story: [SEARCH, { option: true }],
  c: async ({ story }, use, info) => {
    const c = new Case(story, true)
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

/** What both tests act on. */
function hands(page: Page) {
  const left = page.getByRole('complementary', { name: 'Projects and intents' })
  const right = page.getByRole('complementary', { name: 'Conversation and what needs you' })
  const dialog = (name: string) => page.getByRole('dialog', { name })
  const card = (name: string) => page.locator('[data-machine-card]').filter({ hasText: name })
  const choose = async (within: Locator, field: string, option: string) => {
    await within.getByRole('combobox', { name: field }).click()
    await page.getByRole('option', { name: option, exact: true }).click()
  }
  /** The project, its one repository from `source`, and an intent of each title. */
  const project = async (title: string, repository: string, source: (add: Locator) => Promise<void>, listed: string) => {
    await left.getByRole('button', { name: 'Add a project' }).click()
    await dialog('Add a project').getByLabel('Title').fill(title)
    await dialog('Add a project').getByRole('button', { name: 'Add' }).click()
    await expect(left.getByRole('heading', { name: title })).toBeVisible()
    await left.getByRole('button', { name: 'Project settings' }).click()
    const settings = dialog(`Settings of ${title}`)
    await settings.getByRole('region', { name: 'Repositories' }).getByRole('button', { name: 'Add' }).click()
    const add = dialog('Add a repository')
    await add.getByRole('textbox', { name: 'Name' }).fill(repository)
    await source(add)
    await add.getByRole('button', { name: 'Add' }).click()
    await expect(settings.getByRole('listitem')).toContainText(listed)
    await settings.getByRole('button', { name: 'Close' }).click()
  }
  /** An intent made and given to a machine's team. */
  const delegate = async (name: string, title: string, goal: string, machine: string) => {
    await left.getByRole('button', { name: 'New intent' }).click()
    await dialog('New intent').getByLabel('Title').fill(title)
    await dialog('New intent').getByLabel('Goal').fill(goal)
    await dialog('New intent').getByRole('button', { name: 'Add' }).click()
    await left.getByRole('button', { name: `Actions of ${name}` }).click()
    await page.getByRole('button', { name: 'Delegate…' }).last().click()
    await choose(dialog(`Delegate ${name}`), 'Machine', machine)
    await dialog(`Delegate ${name}`).getByRole('button', { name: 'Delegate' }).click()
    await expect(left.locator(`[data-intent="${name}"] [data-machine]`)).toHaveText(machine)
  }
  return { left, right, dialog, card, choose, project, delegate }
}

/** Signed in, the second machine joined, the harness on both: the second machine's id. */
async function joined(page: Page, c: Case): Promise<string> {
  const { left, dialog, card } = hands(page)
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
  return id
}

test('fix search, delegated from the page, is done in the second machine’s directory', async ({ page, c }) => {
  // It has no steps with limits of their own: what does not show ends it here.
  test.setTimeout(2 * 60_000)
  const { left, right, choose, project, delegate } = hands(page)
  const message = (text: string) => right.locator('[data-message]').filter({ hasText: text })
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

  const id = await joined(page, c)

  await project('Search', 'search', async add => {
    await choose(add, 'Source', 'A folder on a machine')
    await choose(add, 'Machine', 'second')
    await add.getByRole('textbox', { name: 'Folder' }).fill(c.notes)
  }, `second:${c.notes}`)
  await delegate('i1', 'fix search', 'A word inside a line is found.', 'second')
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

test.describe('one repository, a team on each of two machines', () => {
  test.use({ story: COPIES })

  test('the code of both is on the page: newer code under the reader, a cut, a merge, a clone made anew, a machine removed', async ({ page, c }) => {
    test.setTimeout(6 * 60_000)
    const { left, right, dialog, card, choose, project, delegate } = hands(page)
    const middle = page.getByRole('main', { name: 'Work' })
    const step = (what: string, body: () => Promise<void>) => test.step(what, () => (c.within(60_000), body()), { timeout: 60_000 })
    const view = (name: string) => middle.getByRole('tab', { name }).click()
    const open = async (intent: string, tab: string) => {
      await left.getByRole('button', { name: new RegExp(`^${intent} `) }).click()
      await expect(right).toContainText(new RegExp(`${intent}\\s*(Here|There) · intent channel`))
      await view(tab)
    }

    const code = middle.locator('[data-code]')
    const hint = code.locator('[data-code-hint]')
    /** The code shown: these files, and this said over it. */
    const shows = async (files: string[], said: string | RegExp = '') => {
      await expect(code.locator('[data-diff-file]')).toHaveCount(files.length)
      await expect(code.locator('[data-file-row]')).toHaveText(files.map(f => new RegExp(f)))
      await expect(hint).toHaveText(said)
    }
    const readAgain = () => code.locator('[data-read-again]').click()
    /** The commits in the panel of the intent's one task, the oldest first; and none is no task's. */
    const made = async (intent: string, subjects: string[]) => {
      await open(intent, 'Flow')
      await middle.getByRole('button', { name: new RegExp(`^${intent}#1 `) }).click()
      await expect(middle.locator('[data-task-panel] [data-io="output"] [data-commit] > span:first-child')).toHaveText(subjects)
      await expect(middle.getByText('Unregistered')).toHaveCount(0)
    }
    /** The user's word to the worker of the intent that is open. */
    const tell = async (text: string) => {
      const to = right.locator('[data-recipient-chip]')
      if (!(await to.innerText()).includes('w-impl')) {
        await to.click()
        await page.locator('[data-picker] [data-pick]').filter({ hasText: 'w-impl' }).click()
      }
      await right.locator('[data-box]').fill(text)
      await right.locator('[data-box]').press('Enter')
    }
    /** The worker was told to add `file`, and stands before the commit. */
    const about = async (file: string) => {
      const asked = c.ran().split('$ workriver task show ').length
      await tell(`Add ${file}.`)
      await expect.poll(() => c.ran().split('$ workriver task show ').length).toBe(asked + 1)
    }

    let id = ''
    await step('two machines, one repository by its address, a team on each', async () => {
      await c.prepare()
      await c.init()
      await c.serve()
      await c.account(ACCOUNT.name, ACCOUNT.password)
      id = await joined(page, c)
      await project('Notes', 'notes', async add => {
        await choose(add, 'Source', 'A remote address')
        await add.getByRole('textbox', { name: 'Address' }).fill(COPIES.remote!)
      }, COPIES.remote!)
      await delegate('i1', 'Here', 'Files made on the first machine.', 'case-host')
      await delegate('i2', 'There', 'Files made on the second machine.', 'second')
    })

    await step('1. the commits of both, in the code and on their tasks', async () => {
      for (const [intent, branch] of [['i1', 'feat/here'], ['i2', 'feat/there']] as const) {
        await open(intent, 'Code')
        await shows(['first.txt'])
        await expect(code.locator('[data-line]').filter({ hasText: branch })).toHaveCount(1)
        await made(intent, ['Add first.txt'])
      }
    })

    await step('2. newer code while it is read: nothing moves until "read again"', async () => {
      await open('i2', 'Code')
      await shows(['first.txt'])
      await about('second.txt')
      await settled(page)
      const before = await places(code)
      c.release('W2')
      await shows(['first.txt'], 'Newer code has arrived.')
      await settled(page)
      await expect.poll(() => moved(code, before)).toEqual([])
      await readAgain()
      await shows(['first.txt', 'second.txt'])
      await made('i2', ['Add first.txt', 'Add second.txt'])
    })

    const cut = /^second cut off since \S.* · this may not be the newest code$/
    await step('3. the second machine cut off: its code stays, and says so; back, what it did meanwhile comes', async () => {
      await open('i2', 'Code')
      await shows(['first.txt', 'second.txt'])
      await about('cut.txt')
      c.link!.cut()
      await shows(['first.txt', 'second.txt'], cut)
      c.release('W2')
      const { worktrees } = c.clone('b')
      await expect.poll(() => c.gitOn('b', '-C', join(worktrees, 'there'), 'log', '-1', '--format=%s')).toBe('Add cut.txt')
      await readAgain()
      await shows(['first.txt', 'second.txt'], cut)
      c.link!.restore()
      await shows(['first.txt', 'second.txt'], 'Newer code has arrived.')
      await readAgain()
      await shows(['cut.txt', 'first.txt', 'second.txt'])
      await made('i2', ['Add first.txt', 'Add second.txt', 'Add cut.txt'])
    })

    await step('4. a line merged and closed: its commits stay on the task, its change in the code', async () => {
      await open('i1', 'Flow')
      await tell('Deliver it.')
      await expect(left.locator('[data-intent="i1"]')).toContainText('Needs you')
      await middle.getByRole('button', { name: /^i1#2 / }).click()
      await middle.locator('[data-task-panel]').getByRole('button', { name: 'Submit' }).click()
      await left.getByRole('button', { name: /ended \(1\)/ }).click()
      await expect(left.locator('[data-intent="i1"]')).toContainText('Done')
      expect(await c.gitOn('a', '--git-dir', c.remote, 'log', '-1', '--format=%s', 'main')).toBe('Add first.txt')
      await made('i1', ['Add first.txt'])
      await view('Code')
      await expect(code.locator('[data-line-picker]')).toHaveText('feat/here · notes (closed)')
      await shows(['first.txt'])
    })

    await step('5. the second machine’s clone removed and made anew: a commit there comes as before', async () => {
      await open('i2', 'Code')
      await shows(['cut.txt', 'first.txt', 'second.txt'])
      const { base, worktrees } = c.clone('b')
      for (const dir of [base, worktrees]) rmSync(dir, { recursive: true })
      await c.gitOn('b', 'clone', '-q', COPIES.remote!, base)
      await c.gitOn('b', '-C', base, 'worktree', 'add', '-q', join(worktrees, 'there'), '-b', 'feat/there', 'main')
      await about('again.txt')
      c.release('W2')
      await shows(['cut.txt', 'first.txt', 'second.txt'], 'Newer code has arrived.')
      await readAgain()
      await shows(['again.txt'])
      await made('i2', ['Add again.txt'])
    })

    await step('6. the second machine removed: its code is still read, and says so', async () => {
      await left.getByRole('button', { name: 'Machines' }).click()
      await card('second').getByRole('button', { name: 'Settings of second' }).click()
      await page.getByRole('button', { name: 'Remove', exact: true }).click()
      await dialog('Remove second').getByRole('button', { name: 'Remove', exact: true }).click()
      await expect(page.locator(`[data-machine-card="${id}"]`)).toContainText('This machine was removed.')
      const removed = 'second was removed · this may not be the newest code'
      await open('i2', 'Code')
      await shows(['again.txt'], removed)
      await readAgain()
      await shows(['again.txt'], removed)
      await made('i2', ['Add again.txt'])
    })
  })
})
