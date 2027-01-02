// The product-path case (docs/design/next/product-path.md 4), step by step: the numbers, the
// words and the limits are the document's. The user acts by a control's role and visible name.
// A failed step ends the case, and its name in the report has its number.
// Not in `pnpm e2e`: that suite runs on the development daemon, this case on the release build,
// which has to be made first. It takes seconds and calls no model (the harness is a script).
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { test as base, expect, type BrowserContext, type Locator, type Page } from '@playwright/test'
import { Case } from './fixture'

const ACCOUNT = { name: 'case', password: 'river-case-2026' }
/** Rule 7. */
const PAGE = 10_000
const TURN = 60_000

const test = base.extend<{ c: Case; beside: BrowserContext }>({
  c: async ({}, use, info) => {
    const c = new Case()
    try {
      await use(c)
      if (info.status !== info.expectedStatus) for (const log of c.logs()) await info.attach(log.name, { path: log.path, contentType: 'text/plain' })
    } finally {
      await c.end()
    }
  },
  /** A second browser of the user's, which only looks (`watch`). */
  beside: async ({ browser }, use) => {
    const beside = await browser.newContext()
    await use(beside)
    await beside.close()
  },
})

async function signIn(page: Page) {
  await page.getByLabel('Account name').fill(ACCOUNT.name)
  await page.getByLabel('Password').fill(ACCOUNT.password)
  await page.getByRole('button', { name: 'Sign in' }).click()
}

/** The theme's own name for a colour as the page computed it; a colour that is none of these stays as it is. */
async function themed(page: Page) {
  const names = new Map(
    await page.evaluate(() => {
      const probe = document.body.appendChild(document.createElement('i'))
      const all = ['--line-2', '--flow-line', '--surface', '--water', '--water-bg', '--you', '--you-bg'].map(name => {
        probe.style.color = `var(${name}, transparent)`
        return [getComputedStyle(probe).color, name] as const
      })
      probe.remove()
      return all
    }),
  )
  return (colour: string) => names.get(colour) ?? colour
}

/** What is drawn of a task's node: its border, its ground and the rings inside its border, each by its colour's name. */
async function drawn(node: Locator) {
  const named = await themed(node.page())
  const s = await node.evaluate(el => {
    const { borderStyle, borderWidth, borderColor, backgroundColor, boxShadow } = getComputedStyle(el)
    const border = el.checkVisibility({ opacityProperty: true, visibilityProperty: true }) && borderStyle === 'solid' && parseFloat(borderWidth) > 0
    return { border: border ? borderColor : 'none', ground: backgroundColor, shadow: boxShadow }
  })
  // A ring inside the border is an inset shadow with no offset and no blur; the one listed first lies over the next.
  const rings = [...s.shadow.matchAll(/([a-z]+\([^)]*\)) 0px 0px 0px ([\d.]+)px inset/g)].map(m => ({ colour: named(m[1]!), to: Number(m[2]) }))
  return { border: named(s.border), ground: named(s.ground), rings: rings.filter((ring, i) => ring.to > (rings[i - 1]?.to ?? 0)).map(ring => ring.colour) }
}

/**
 * The colour's name of an edge's line, 'none' when nothing of it is seen. Its box may have no
 * width, as a straight line down has none, which Playwright's own `toBeVisible` takes for hidden.
 */
async function lineOf(edge: Locator) {
  const named = await themed(edge.page())
  const stroke = await edge.locator('path.react-flow__edge-path').evaluate(path => {
    const s = getComputedStyle(path)
    const m = path instanceof SVGPathElement ? path.getScreenCTM() : null
    if (!m || m.a * m.d === m.b * m.c) return 'none' // collapsed by a transform
    const box = path.getBoundingClientRect()
    const seen = Math.max(box.width, box.height) > 0 && path.checkVisibility({ opacityProperty: true, visibilityProperty: true })
    return seen && parseFloat(s.strokeWidth) > 0 && parseFloat(s.strokeOpacity) > 0 ? s.stroke : 'none'
  })
  return named(stroke)
}

/** A gate's double frame: its border, and inside it a line of the same colour. */
const GATE = {
  notStarted: { border: '--line-2', ground: '--surface', rings: ['--surface', '--line-2'] },
  waiting: { border: '--you', ground: '--you-bg', rings: ['--you-bg', '--you'] }, // violet
}

test('the product path', async ({ page, beside, c }) => {
  const left = page.getByRole('complementary', { name: 'Projects and intents' })
  const middle = page.getByRole('main', { name: 'Work' })
  const right = page.getByRole('complementary', { name: 'Conversation and what needs you' })
  const dialog = (name: string) => page.getByRole('dialog', { name })
  const project = left.getByRole('button', { name: /^Case notes/ })
  const i1 = left.getByRole('button', { name: /^i1 / })
  const number = (row: Locator) => row.locator('[data-need]')
  /**
   * `i1`'s row says exactly this: its head (name, title, size, number), its state and its machine.
   * The row that is picked has the last two under its button, any other has them in it.
   */
  const says = async (head: string, state: string, machine: string) => {
    const row = left.locator('[data-intent="i1"]')
    await expect(row.getByText(state, { exact: true })).toBeVisible()
    await expect(row.locator('[data-machine]')).toBeVisible()
    await expect(row.locator('[data-machine]')).toHaveText(machine)
    await expect(i1).toHaveAccessibleName(new RegExp(`^${head}( ${state} ${machine})?$`))
  }
  const view = (name: string) => middle.getByRole('tab', { name }).click()
  /** The line's entry in the key. Where it stands and its merge's result are read by their attributes: the entry holds every word it can say, unseen, for their room. */
  const line = middle.locator('[data-line]')
  const task = (name: string) => middle.getByRole('button', { name: new RegExp(`^${name} `) })
  /** A line under the agents' "closed" fold. */
  const closed = middle.locator('[data-closed]').getByRole('listitem')
  /** An agent's line in either group: one that closes while the list is open keeps its place. */
  const agent = middle.locator('[data-agents] li[data-agent]')
  const message = (text: string) => right.locator('[data-message]').filter({ hasText: text })
  /**
   * What is written to an agent is in the channel, and folded until the user asks for it.
   * Read with the switch on, then folded again: every other step sees the page as it is by default.
   */
  const toAgent = async (text: string, read = (m: Locator) => expect(m).toBeVisible()) => {
    const shown = right.getByRole('switch', { name: 'Shown: agent → agent, workriver → agent' })
    await expect(shown).not.toBeChecked()
    await shown.click()
    await read(message(text))
    await shown.click()
    await expect(message(text)).toHaveCount(0)
  }
  const choose = async (within: Locator, field: string, option: string) => {
    await within.getByRole('combobox', { name: field }).click()
    await page.getByRole('option', { name: option, exact: true }).click()
  }

  /**
   * Opens "needs you" to its rows. An open list takes no new row by itself (page.md 7.2), and it
   * is read apart from the numbers on the left: opened before its own read has the row, it says
   * "1 new", which the user presses.
   */
  const openNeeds = async () => {
    await right.getByRole('tab', { name: 'Needs you' }).click()
    const come = right.getByRole('button', { name: /^\d+ new$/ })
    await expect(come.or(right.getByRole('listitem')).first()).toBeVisible()
    if (await come.isVisible()) await come.click()
  }

  // Pages of the user's other browser, each at the lines of some agents, with no conversation
  // open: an open one reads its messages, and what the case checks as unread would be gone. A line
  // that says "stopped", or a start after the first (workriver starts a stopped agent again, so
  // the word may be gone before it is drawn, and the count stays), fails the step that waits for
  // an agent's turn at once, with which of the two it is and the line's words.
  let stop: (e: Error) => void
  const stopped = new Promise<never>((_, no) => (stop = no))
  stopped.catch(() => {}) // Read by the step it is raced in.
  const watch = async (lines: Page, tab: string) => {
    await lines.getByRole('tab', { name: 'Needs you' }).click()
    await lines.getByRole('tab', { name: tab }).click()
    const again = lines.locator('[data-start]').filter({ hasNotText: /^start [01]$/ })
    const says = lines.locator('[data-says]').filter({ hasText: /\bstopped\b/ })
    const line = lines.locator('[data-agent]').filter({ has: again.or(says) }).first()
    line.waitFor().then(
      async () => {
        const words = (await line.innerText()).replace(/\s+/g, ' ')
        stop(new Error(`${/\bstopped\b/.test(words) ? 'an agent is stopped' : 'an agent stopped and was started again'}: ${words}`))
      },
      () => {}, // The tab ended with the test: nothing stopped.
    )
  }

  const step = (n: number | '15a', what: string, limit: number, body: () => Promise<void>) =>
    test.step(
      `step ${n}: ${what}`,
      () => {
        c.within(limit)
        return limit === TURN ? Promise.race([body(), stopped]) : body()
      },
      { timeout: limit },
    )

  await step(1, 'the fixture; init writes the settings', PAGE, async () => {
    await c.prepare()
    expect(await c.init()).toBe(`${join(c.data, 'workriver.json')}\nnext: workriver serve --data '${c.data}'\n`)
    const { machine_id, ...rest } = JSON.parse(readFileSync(join(c.data, 'workriver.json'), 'utf8'))
    expect(machine_id).toMatch(/^[0-9a-f-]{36}$/)
    expect(rest).toEqual({ machine_name: 'case-host', socket: join(c.data, 'api.sock'), page_port: c.port })
  })

  await step(2, 'both services start; the sign-in form', PAGE, async () => {
    await c.serve()
    await page.goto(`http://127.0.0.1:${c.port}/`)
    await expect(page.getByRole('button', { name: 'Sign in' })).toBeVisible()
  })

  await step(3, 'the account, on a terminal', PAGE, async () => {
    expect(await c.account(ACCOUNT.name, ACCOUNT.password)).toContain('Account «case» created.')
  })

  await step(4, 'sign in', PAGE, async () => {
    await signIn(page)
    await expect(middle.getByRole('heading', { name: 'Add your first project' })).toBeVisible()
    await expect(right.getByText('Pick a project on the left.')).toBeVisible()
  })

  await step(5, 'add Claude Code on the machine’s card', PAGE, async () => {
    await middle.getByRole('button', { name: 'Add a project' }).click()
    await expect(dialog('Add a project')).toContainText('No harness is available on “case-host”. Open Machines, choose Add harness on its card, and confirm.')
    await dialog('Add a project').getByRole('button', { name: 'Cancel' }).click()
    await left.getByRole('button', { name: 'Machines' }).click()
    const card = page.locator('[data-machine-card]') // not by role: read under the open dialog too
    await expect(card).toHaveCount(1)
    await expect(card).toContainText('case-host')
    // The check runs on the machine: its service has to be there.
    await expect(card).toContainText('· connected')
    await expect(card).toContainText('No harness added yet.')
    await card.getByRole('button', { name: 'Add harness' }).click()
    const add = dialog('Add a harness to case-host')
    await add.getByRole('checkbox', { name: 'Claude Code' }).check()
    await expect(add.getByRole('textbox', { name: 'Path to Claude Code' })).toHaveValue(c.claude)
    await expect(add).toContainText('2.1.340')
    await expect(add.getByRole('checkbox', { name: 'Codex' })).not.toBeChecked()
    await expect(card).toContainText('No harness added yet.')
    await add.getByRole('button', { name: 'Confirm' }).click()
    const rows = card.getByRole('table').getByRole('row')
    await expect(rows).toHaveCount(2)
    await expect(rows.nth(1)).toContainText('claude')
    await expect(rows.nth(1)).toContainText('2.1.340')
  })

  await step(6, 'add the project', PAGE, async () => {
    await left.getByRole('button', { name: 'Add a project' }).click()
    const add = dialog('Add a project')
    await add.getByLabel('Title').fill('Case notes')
    for (const role of ['Manager', 'Teamlead']) await expect(add.getByRole('group', { name: role }).getByRole('combobox', { name: 'Harness' })).toHaveText('claude')
    await expect(add).toContainText('Add starts the project’s manager on “case-host”.')
    await add.getByRole('button', { name: 'Add' }).click()
    await expect(left.getByRole('heading', { name: 'Case notes' })).toBeVisible()
    await expect(left.locator('[data-manager-line]')).toBeVisible()
    await expect(middle.getByText('No intents started yet')).toBeVisible()
  })

  await step(7, 'add the repository', PAGE, async () => {
    await left.getByRole('button', { name: 'Project menu' }).click()
    await page.getByRole('button', { name: 'Project settings' }).click()
    const settings = dialog('Settings of Case notes')
    await settings.getByRole('region', { name: 'Repositories' }).getByRole('button', { name: 'Add' }).click()
    const add = dialog('Add a repository')
    await add.getByRole('textbox', { name: 'Name' }).fill('notes')
    await choose(add, 'Source', 'A folder on a machine')
    await choose(add, 'Machine', 'case-host')
    await add.getByRole('textbox', { name: 'Folder' }).fill(c.notes)
    await add.getByRole('button', { name: 'Add' }).click()
    await expect(settings.getByRole('listitem')).toContainText(`case-host:${c.notes}`)
    await expect(settings.getByRole('listitem')).toContainText('notes')
    await settings.getByRole('button', { name: 'Close' }).click()
  })

  await step(8, 'the manager is up', TURN, async () => {
    const other = await beside.newPage()
    await other.goto(page.url())
    await signIn(other)
    await other.getByRole('button', { name: /^Case notes/ }).click()
    await watch(other, 'Manager')
    await view('Manager')
    await expect(left.locator('[data-manager-line]')).toContainText('idle since')
    await expect(middle.getByRole('listitem').filter({ hasText: 'manager' }).first()).toContainText('idle since')
  })

  await step(9, 'a new intent', PAGE, async () => {
    await left.getByRole('button', { name: 'New intent' }).click()
    const add = dialog('New intent')
    await add.getByLabel('Title').fill('Second line')
    await add.getByLabel('Goal').fill('Add the line two to notes.txt.')
    await choose(add, 'Size', 'S')
    await expect(add.getByRole('combobox', { name: 'Harness' })).toHaveText('claude')
    await add.getByRole('button', { name: 'Add' }).click()
    await says('i1 Second line S', 'Draft', 'no machine yet')
  })

  await step(10, 'delegate it; the team starts', TURN, async () => {
    await left.getByRole('button', { name: 'Actions of i1' }).click()
    await page.getByRole('button', { name: 'Delegate' }).last().click()
    await choose(dialog('Delegate i1'), 'Machine', 'case-host')
    await dialog('Delegate i1').getByRole('button', { name: 'Delegate' }).click()
    await says('i1 Second line S', 'Waiting to start', 'case-host')
    const agents = await beside.newPage()
    await agents.goto(page.url())
    await watch(agents, 'Agents')
    c.release('teamlead')
    await says('i1 Second line S', 'Under way', 'case-host')
    await toAgent('This intent is delegated to you.')
  })

  await step(11, 'the line, its tasks and a worker', TURN, async () => {
    c.release('L1')
    await expect(task('i1#1')).toContainText('Add the second line')
    await expect(task('i1#2')).toContainText('Read notes.txt')
    // The worker may have delivered by now: the gate then waits already. The edge takes the gate's state: not done, neutral.
    await expect(async () => expect([GATE.notStarted, GATE.waiting]).toContainEqual(await drawn(task('i1#2')))).toPass()
    await expect.poll(() => lineOf(middle.getByLabel('i1#2 comes after i1#1'))).toBe('--flow-line')
    await expect(line).toContainText(/feat\/second-line\s*notes/)
    // As the gate above: once the worker has delivered, it waits for the user (step 13).
    await expect(line.locator('[data-stands]')).toHaveAttribute('data-stands', /^(working|waiting)$/)
    await expect(message('Implement: Add the second line')).toContainText(/i1#1.*assigned to w-impl/)
  })

  await step(12, 'the worker delivers', TURN, async () => {
    await task('i1#1').click() // its thread holds the card
    await toAgent('delivered by', async m => {
      await expect(m).toContainText(/i1#1\s*delivered by w-impl/)
      // What it delivered is in the task's panel; the card has the way to it.
      await m.getByRole('button', { name: 'see the result' }).click()
    })
    await expect(middle.locator('[data-task-panel] [data-io="output"]')).toContainText('Added the line two to notes.txt.')
    await expect.poll(() => drawn(task('i1#1'))).toEqual({ border: '--water', ground: '--water-bg', rings: [] })
  })

  await step(13, 'the gate waits for the user', TURN, async () => {
    await says('i1 Second line S 1', 'Needs you', 'case-host')
    await expect.poll(() => drawn(task('i1#2'))).toEqual(GATE.waiting)
    await expect(line.locator('[data-stands]')).toHaveAttribute('data-stands', 'waiting')
    await openNeeds()
    await expect(right.locator('[data-group="blocking"]')).toContainText(/Blocking\s*1/)
    await expect(right.getByRole('listitem')).toContainText(/i1#2\s*Manual test\s*Read notes\.txt/)
    await left.getByRole('button', { name: 'All projects' }).click()
    await expect(number(project)).toHaveText('1')
    await project.click()
    await i1.click()
  })

  await step(14, 'the worker is closed', TURN, async () => {
    await view('Agents')
    await middle.getByRole('button', { name: /^closed/ }).click()
    await expect(agent.filter({ hasText: 'w-impl' })).toContainText('closed by its teamlead')
  })

  await step(15, 'the user passes the gate', PAGE, async () => {
    await view('Flow')
    await task('i1#2').click() // its panel holds the form
    const panel = middle.locator('[data-task-panel]')
    await panel.getByRole('radio', { name: 'OK' }).click() // nothing is picked at first
    await panel.getByRole('button', { name: 'Answer', exact: true }).click()
    await expect(panel.locator('[data-answer="confirmed"]')).toContainText('OK')
    await right.getByRole('tab', { name: 'Conversation' }).click()
    await expect(right.locator('[data-card="gate"]')).toContainText('answered: OK')
    await expect(number(i1)).toHaveCount(0)
    await left.getByRole('button', { name: 'All projects' }).click()
    await expect(project).toBeVisible()
    await expect(number(project)).toHaveCount(0)
    await project.click()
    await i1.click()
  })

  await step('15a', 'the teamlead asks the user, who answers', TURN, async () => {
    c.release('L3')
    await says('i1 Second line S 1', 'Needs you', 'case-host')
    await openNeeds()
    const row = right.locator('[data-row="question"]')
    await expect(row).toContainText(/teamlead asks.*Keep the branch after the merge\?/)
    await row.getByRole('button').click()
    const form = middle.locator('[data-answer-page]').getByRole('region', { name: 'Output' })
    await form.getByRole('radio', { name: 'Delete it' }).click()
    await form.getByRole('button', { name: 'Answer', exact: true }).click()
    await expect(form.locator('[data-answered]')).toBeVisible()
    await expect(number(i1)).toHaveCount(0)
  })

  let commit = ''

  // The teamlead asks for it once the answer has reached it.
  await step(16, 'the teamlead asks for the merge', TURN, async () => {
    c.release('L3a')
    await says('i1 Second line S 1', 'Needs you', 'case-host')
    await openNeeds()
    const row = right.locator('[data-row="gate"]').filter({ has: page.locator('[data-commit]') })
    await expect(row).toContainText(/i1#3\s*Merge\s*Add the second line/)
    commit = await row.locator('[data-commit]').innerText()
    await row.getByRole('button').click()
    const panel = middle.locator('[data-answer-page]')
    await expect(panel.locator('[data-fact="merge"]')).toHaveText('feat/second-line into main (notes)')
    await expect(panel.locator('[data-fact="commit"]')).toContainText(new RegExp(`^${commit}[0-9a-f]{32}`))
    // Its machine sends what the worker committed when its turn ends.
    await expect(panel.locator('[data-copy] > :not(.invisible)')).toHaveText('the head of its branch, as last copied')
    await expect(panel.locator('[data-fact="reviewed"]')).toContainText('no review of this commit')
    await expect(panel.locator('[data-of-lead]')).toContainText('notes.txt has its second line.')
  })

  await step(17, 'the user agrees to the merge', PAGE, async () => {
    const panel = middle.locator('[data-answer-page]')
    await panel.getByRole('radio', { name: /^Yes/ }).click() // neither is picked at first
    await panel.getByRole('button', { name: 'Answer', exact: true }).click()
    await expect(panel.locator('[data-answer="confirmed"]')).toContainText('Yes')
    await expect(number(i1)).toHaveCount(0)
  })

  /** The project's merge requests, all of them: the case has one. */
  const merge = middle.locator('[data-merges]').getByRole('listitem')
  const toMerges = async () => {
    await left.getByRole('button', { name: /^Project page/ }).click()
    await view('Merges')
  }

  await step(18, 'the line closed, a merge asked', TURN, async () => {
    await toMerges()
    await expect(merge).toHaveCount(1)
    await expect(merge).toContainText(new RegExp(`notes\\s*feat/second-line\\s*${commit}\\s*no result yet`))
    await expect(merge).toContainText('no review of this commit')
    await i1.click()
    // Opened after the request is there: one that comes while the key is drawn waits until it is drawn again.
    await view('Flow')
    await expect(line.locator('[data-stands]')).toHaveAttribute('data-stands', 'closed')
    await expect(line.locator('[data-result]')).toHaveAttribute('data-result', 'requested')
  })

  await step(19, 'the manager says to merge', TURN, async () => {
    c.release('M1')
    await toAgent('merge now', m => expect(m).toContainText(/manager.*→ teamlead/))
  })

  await step(20, 'merged; the team is finished', TURN, async () => {
    await toMerges()
    await expect(merge).toHaveCount(1)
    await expect(merge).toContainText(`merged ${commit} (fast-forward)`)
    await says('i1 Second line S', 'Finished, with the manager', 'case-host')
    expect((await c.git('rev-parse', 'main')).slice(0, 8)).toBe(commit)
    expect(await c.git('log', '-1', '--format=%s', 'main')).toBe('Add the second line')
    expect(readFileSync(join(c.notes, 'notes.txt'), 'utf8')).toBe('one\ntwo\n')
  })

  await step(21, 'the teamlead is closed, the manager told', TURN, async () => {
    await i1.click()
    await view('Agents')
    await middle.getByRole('button', { name: /^closed/ }).click()
    await expect(agent.filter({ hasText: 'teamlead' }).filter({ hasNotText: 'w-impl' })).toContainText('closed by workriver')
    await toAgent('The team is closed: the intent can be done.')
  })

  await step(22, 'the intent is done, the user told', TURN, async () => {
    c.release('M2')
    await left.getByRole('button', { name: /ended \(1\)/ }).click()
    await says('i1 Second line S', 'Done', 'case-host')
    await left.getByRole('button', { name: 'All projects' }).click()
    await expect(number(project)).toHaveText('1')
    // Not its channel yet, which reads it (step 23).
    await openNeeds()
    await expect(right.getByRole('listitem')).toContainText(/i1 is done: notes\.txt has its second line\..*manager.*Case notes, its channel/s)
  })

  await step(23, 'the user reads it; nothing is left running', PAGE, async () => {
    await project.click()
    await right.getByRole('tab', { name: 'Conversation' }).click()
    await expect(message('i1 is done: notes.txt has its second line.')).toBeVisible()
    await left.getByRole('button', { name: 'All projects' }).click()
    await expect(project).toBeVisible()
    await expect(number(project)).toHaveCount(0)
    await project.click()
    await left.getByRole('button', { name: /ended \(1\)/ }).click()
    await i1.click()
    await view('Agents')
    await middle.getByRole('button', { name: 'closed (2)' }).click()
    await expect(closed).toHaveCount(2)
    for (const line of await closed.all()) await expect(line).toHaveAttribute('data-row', 'closed') // 5.3 row 6, not row 5
    await expect(middle).not.toContainText('still running')
  })
})
