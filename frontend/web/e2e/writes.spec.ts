// The user's actions on the left column, one test per row of page.md 10 (W1 to W17 but W7,
// which is the machines' view, P7). Each goes through the page to the service and checks
// what the service recorded or refused, and what the page shows after.
import { act, choose, enter, expect, idleManager, idleTeamlead, launchTest, managersRestarted, pick, rewrite, row, test } from './fixtures'
import { project, signIn } from './daemon'

test('the left column draws the supplied words and offers only the supplied acts', async ({ page, d }) => {
  await page.route('**/api/projects/*/sidebar', r =>
    rewrite(r, body => {
      for (const i of body.items) {
        if (i.no === 13) Object.assign(i, { shown: { word: 'finished' }, acts: ['edit'] })
        if (i.no === 14) Object.assign(i, { shown: { word: 'stuck', lead: 'lost', reason: null }, acts: [] })
        if (i.no === 15) Object.assign(i, { shown: { word: 'needs_you' }, acts: [] })
      }
    }),
  )
  await enter(page, d, 'harbor')
  await pick(page, 'i13')
  await expect(row(page, 'i13')).toContainText('Finished, with the manager')
  await expect(row(page, 'i13').locator('[data-act]')).toHaveCount(0)
  await expect(row(page, 'i14')).toContainText('Stuck')
  await expect(row(page, 'i15')).toContainText('Needs you')
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('W1: add a project', async ({ page, d }) => {
  await signIn(page, d)
  await page.getByRole('button', { name: 'Add a project' }).first().click()
  const dialog = page.getByRole('dialog')
  await dialog.getByLabel('Title').fill('tidewater')
  await dialog.getByRole('button', { name: 'Add', exact: true }).click()
  await expect(dialog).toBeHidden()
  await expect(page).toHaveURL(/\/p\/[^/]+$/)
  await expect(page.locator('[data-level="two"] h2')).toHaveText('tidewater')
  const ps = await d.api.get('/api/projects')
  expect(ps.items.map((p: { title: string }) => p.title)).toContain('tidewater')
})

test('W2: edit a project', async ({ page, d }) => {
  await enter(page, d, 'harbor')
  await page.getByRole('button', { name: 'Project menu' }).click()
  await page.getByRole('button', { name: 'Project settings' }).click()
  const dialog = page.getByRole('dialog')
  const general = dialog.getByRole('region', { name: 'General' })
  await general.getByLabel('Title').fill('harbor two')
  await general.getByRole('button', { name: 'Save' }).click()
  await page.keyboard.press('Escape')
  await expect(page.locator('[data-level="two"] h2')).toHaveText('harbor two')
})

// The switch of the user's yes: a press saves it, and what it shows is what the service recorded.
for (const width of [1440, 420])
  test(`W2: whether a merge needs the user's yes, in a page ${width} px wide`, async ({ page, d }) => {
    const path = `/api/projects/${(await project(d, 'harbor')).id}`
    const recorded = async () => (await d.api.get<{ project: { merge_yes: string } }>(path)).project.merge_yes
    await page.setViewportSize({ width, height: 900 })
    await signIn(page, d)
    // Not read yet, the project has no settings to open, so no position is shown.
    let letGo!: () => void
    const held = new Promise<void>(ok => (letGo = ok))
    await page.route(u => u.pathname === path, async r => (await held, r.continue()))
    // Narrow, one part shows at a time, and the address just gone to shows the work.
    const projects = async () => { if (width < 960) await page.locator('[data-width="narrow"] > nav button').nth(0).click() }
    await projects()
    await page.locator('[data-level="one"] [data-project="harbor"] .row-main').click()
    await projects()
    const menu = page.getByRole('button', { name: 'Project menu' })
    await expect(page.locator('[data-level="two"]')).toBeVisible()
    await expect(menu).toHaveCount(0)
    letGo()
    await menu.click()
    await page.getByRole('button', { name: 'Project settings' }).click()
    const yes = page.getByRole('region', { name: 'General' }).getByRole('switch', { name: 'Merges need your yes' })
    const ask = page.getByRole('dialog', { name: 'Turn off "Merges need your yes"?' })
    await expect(yes).toBeChecked()
    await yes.click()
    await expect(ask).toBeInViewport({ ratio: 1 })
    await ask.getByRole('button', { name: 'Cancel' }).click()
    await expect(ask).toHaveCount(0)
    await expect(yes).toBeChecked()
    expect(await recorded()).toBe('user')
    await yes.click()
    await ask.getByRole('button', { name: 'Turn off' }).click()
    await expect(ask).toHaveCount(0)
    await expect(yes).not.toBeChecked()
    expect(await recorded()).toBe('none')
    await yes.click()
    await expect(yes).toBeChecked()
    await expect(ask).toHaveCount(0)
    expect(await recorded()).toBe('user')
    await page.unrouteAll({ behavior: 'ignoreErrors' })
  })

test('W3: add, edit and remove a repository', async ({ page, d }) => {
  await enter(page, d, 'harbor')
  await page.getByRole('button', { name: 'Project menu' }).click()
  await page.getByRole('button', { name: 'Project settings' }).click()
  const repos = page.getByRole('region', { name: 'Repositories' })
  await repos.getByRole('button', { name: 'Add', exact: true }).click()
  const form = page.getByRole('dialog', { name: 'Add a repository' })
  await form.getByLabel('Name').fill('docs')
  await form.getByLabel('Address').fill('https://example.invalid/docs.git')
  await form.getByRole('button', { name: 'Add', exact: true }).click()
  const docs = repos.locator('[data-repository="docs"]')
  await expect(docs).toContainText('https://example.invalid/docs.git')
  await docs.getByRole('button', { name: 'Edit' }).click()
  const edit = page.getByRole('dialog', { name: 'Source of docs' })
  await edit.getByLabel('Address').fill('https://example.invalid/docs-2.git')
  await edit.getByRole('button', { name: 'Save' }).click()
  await expect(docs).toContainText('docs-2.git')
  await docs.getByRole('button', { name: 'Remove' }).click()
  const ask = page.getByRole('dialog', { name: 'Remove docs?' })
  await ask.getByRole('button', { name: 'Remove' }).click()
  await expect(docs).toHaveCount(0)
})

test('W5: archive a project', async ({ page, d }) => {
  await enter(page, d, 'harbor')
  await page.getByRole('button', { name: 'Project menu' }).click()
  await page.getByRole('button', { name: 'Project settings' }).click()
  await page.getByRole('dialog').getByRole('button', { name: 'Archive' }).click()
  await page.getByRole('dialog', { name: 'Archive harbor?' }).getByRole('button', { name: 'Archive' }).click()
  await page.getByRole('button', { name: 'All projects' }).click()
  await expect(page.locator('[data-level="one"] [data-project="lantern"]')).toBeVisible()
  await expect(page.locator('[data-level="one"] [data-project="harbor"]')).toHaveCount(0)
})

test("W6: start the manager again; the service's refusal is shown in place", async ({ page, d }) => {
  // The development daemon starts this machine's managers again itself, so none stays
  // stopped: the page is told its manager stopped (by the project's read, which carries the
  // manager's line), and the service refuses the start.
  await page.route(
    u => /^\/api\/projects\/[^/]+$/.test(u.pathname),
    r =>
      rewrite(r, body => {
        Object.assign(body.manager, { state: 'stopped', start_again: true, start_error: { kind: 'text', text: 'made up' }, situation: { row: 'stopped' } })
      }),
  )
  // Once the daemon starts a new generation, the service refuses another start.
  const harbor = await project(d, 'harbor')
  await managersRestarted(d, harbor.id)
  await enter(page, d, 'harbor')
  const line = page.locator('[data-level="two"] [data-manager-line]')
  await expect(line).toContainText('stopped: made up')
  const answered = page.waitForResponse(r => r.request().method() === 'POST' && /\/api\/projects\/[^/]+\/start-again$/.test(r.url()))
  await line.getByRole('button', { name: 'Start again' }).click()
  expect((await answered).status()).toBe(422)
  await expect(line.getByRole('alert')).toContainText('The manager is still running.')
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('W8: a new intent', async ({ page, d }) => {
  await enter(page, d, 'harbor')
  await page.getByRole('button', { name: 'New intent' }).click()
  const dialog = page.getByRole('dialog')
  await dialog.getByLabel('Title').fill('Cache the index')
  await dialog.getByLabel('Goal').fill('Reads of the index come from a cache.')
  await dialog.getByRole('button', { name: 'Add', exact: true }).click()
  await expect(page).toHaveURL(/\/p\/[^/]+\/i\/[^/]+$/)
  await expect(page.locator('[data-level="two"] .picked')).toContainText('Cache the index')
  await expect(page.locator('[data-level="two"] .picked')).toContainText('Draft')
})

test('W9: edit an intent', async ({ page, d }) => {
  await enter(page, d, 'harbor')
  await pick(page, 'i13')
  await act(page, 'i13', 'Edit')
  const dialog = page.getByRole('dialog', { name: 'Edit i13' })
  await dialog.getByLabel('Title').fill('Speed up the cache, again')
  await dialog.getByRole('button', { name: 'Save' }).click()
  await expect(row(page, 'i13')).toContainText('Speed up the cache, again')
})

test("W10: a draft's teamlead", async ({ page, d }) => {
  await enter(page, d, 'harbor')
  await pick(page, 'i12')
  await act(page, 'i12', 'Teamlead’s harness and model')
  const dialog = page.getByRole('dialog', { name: 'Teamlead of i12' })
  await dialog.getByLabel('Model').fill('made-up-other')
  await dialog.getByRole('button', { name: 'Save' }).click()
  await expect(dialog).toBeHidden()
  const harbor = await project(d, 'harbor')
  const read = await d.api.get(`/api/intents/${harbor.intent(12).id}`)
  expect(read.intent.lead.model).toBe('made-up-other')
})

test('W10, W13: a done intent of an archived project offers neither, in its row or at the foot of its channel', async ({ page, d }) => {
  await enter(page, d, 'harbor')
  await page.getByRole('button', { name: /ended/i }).click()
  const done = page.locator('[data-ended] [data-intent="i1"]')
  await done.locator('.row-main').click()
  const channel = page.locator('aside').filter({ has: page.locator('[data-conversation-title]') })
  await expect(channel.getByRole('button', { name: 'Reopen' })).toBeVisible()
  await expect(done.locator('[data-act]')).toHaveText('Reopen')
  expect((await d.api.post(`/api/projects/${(await project(d, 'harbor')).id}/archive`)).status).toBe(200)
  await page.reload()
  await page.getByRole('button', { name: /ended/i }).click()
  await expect(done).toBeVisible()
  await expect(done.locator('[data-act]')).toHaveCount(0)
  await expect(channel.locator('[data-conversation-title]')).toContainText('i1')
  await expect(channel.getByRole('button', { name: 'Reopen' })).toHaveCount(0)
  // Nothing may be done to it: it has no menu.
  await expect(done.getByRole('button', { name: 'Actions of i1' })).toHaveCount(0)
})

test.describe('with a teamlead the user closed', () => {
  const harbor = "(select id from project where title='harbor')"
  const lead = `(select id from agent where role='teamlead' and intent_id=(select id from intent where no=14 and project_id=${harbor}))`
  test.use({
    seeded: {
      profile: 'small',
      options: {
        edit: `
    update agent set state='closed',closed_generation=generation,close_outcome='{"ended":[],"alive":[],"unverifiable":[]}' where id=${lead};
    update delivery set by='human', agent_id=${lead},generation=(select generation from agent where id=${lead}) where rowid=(select rowid from delivery where kind='close' and agent_id in (select id from agent where project_id=${harbor}) limit 1);`,
      },
    },
  })

  test('W10: another harness for it, and its next start takes it', async ({ page, d }) => {
    const p = await project(d, 'harbor')
    const intent = p.intent(14).id
    await enter(page, d, 'harbor')
    await pick(page, 'i14')
    await act(page, 'i14', 'Teamlead’s harness and model')
    const dialog = page.getByRole('dialog', { name: 'Teamlead of i14' })
    await expect(dialog).toContainText('The same harness goes on with its conversation if that is still there; another harness begins a new one. The tasks and messages stay.')
    // Another harness empties the model; the saved one brings its own back.
    await choose(dialog, page, 'Harness', 'claude')
    await expect(dialog.getByLabel('Model')).toHaveValue('')
    await choose(dialog, page, 'Harness', 'codex')
    await expect(dialog.getByLabel('Model')).toHaveValue('made-up-lead')
    await choose(dialog, page, 'Harness', 'claude')
    await dialog.getByLabel('Model').fill('made-up-other')
    await dialog.getByRole('button', { name: 'Save' }).click()
    await expect(dialog).toBeHidden()
    const read = await d.api.get(`/api/intents/${intent}`)
    expect(read.intent.lead).toEqual({ harness: 'claude', model: 'made-up-other' })
    const ran = async () => {
      const { agent } = await d.api.get<{ agent: { harness: string; model: string; generation: number } }>(`/api/agents/${read.team.lead}`)
      return [agent.harness, agent.model, agent.generation]
    }
    // It starts nothing by itself: the teamlead is as its last start ran it.
    expect(await ran()).toEqual(['codex', 'made-up-lead', 1])
    await act(page, 'i14', 'Start again')
    await expect.poll(ran).toEqual(['claude', 'made-up-other', 2])
  })

  test('W10: offered on a done intent, and not while the teamlead runs', async ({ page, d }) => {
    const lead = page.locator('[data-slot=popover-content]').getByRole('button', { name: 'Teamlead’s harness and model' })
    const { intent } = await idleTeamlead(d)
    const no = (await project(d, 'harbor')).intents.find(i => i.id === intent)!.no
    await enter(page, d, 'harbor')
    await pick(page, `i${no}`)
    await row(page, `i${no}`).getByRole('button', { name: `Actions of i${no}` }).click()
    await expect(page.locator('[data-slot=popover-content]').getByRole('button', { name: 'Edit' })).toBeVisible()
    await expect(lead).toHaveCount(0)
    await page.keyboard.press('Escape')
    await page.getByRole('button', { name: /ended/i }).click()
    const done = page.locator('[data-ended] [data-intent="i1"]')
    await done.locator('.row-main').click()
    await done.getByRole('button', { name: 'Actions of i1' }).click()
    await expect(lead).toBeVisible()
  })
})

test('W11: rank an intent by keys, in one write', async ({ page, d }) => {
  await enter(page, d, 'harbor')
  const names = () => page.locator('[data-level="two"] [data-intent]').evaluateAll(rs => rs.map(r => r.getAttribute('data-intent')))
  // Every intent that has started (page.md 4, "Which intents"): the seed's i16 is the draft a
  // started to-do made (W18a), ranked last.
  await expect.poll(names).toEqual(['i12', 'i13', 'i14', 'i15', 'i16'])
  await pick(page, 'i12')
  const writes: string[] = []
  page.on('request', r => r.method() === 'POST' && writes.push(r.url()))
  await row(page, 'i12').locator('.row-main').press('Alt+ArrowDown')
  await expect.poll(names).toEqual(['i13', 'i12', 'i14', 'i15', 'i16'])
  expect(writes.filter(u => u.endsWith('/rank'))).toHaveLength(1)
})

test('W11: rank an intent by dragging it, its row a button', async ({ page, d }) => {
  await enter(page, d, 'harbor')
  const names = () => page.locator('[data-level="two"] [data-intent]').evaluateAll(rs => rs.map(r => r.getAttribute('data-intent')))
  await expect.poll(names).toEqual(['i12', 'i13', 'i14', 'i15', 'i16'])
  await row(page, 'i14').locator('.row-main').dragTo(row(page, 'i12'))
  await expect.poll(names).toEqual(['i14', 'i12', 'i13', 'i15', 'i16'])
  await expect.poll(async () => (await d.api.get<{ items: { no: number }[] }>(`/api/projects/${(await project(d, 'harbor')).id}/sidebar`)).items.map(i => i.no)).toEqual([14, 12, 13, 15, 16])
})

test('W12: delegate a draft to a machine', async ({ page, d }) => {
  await enter(page, d, 'harbor')
  await pick(page, 'i12')
  await expect(page.locator('[data-not-delegated]').getByRole('button', { name: 'Delegate' })).toBeVisible()
  await expect(row(page, 'i12').locator('[data-act="delegate"]')).toHaveCount(0)
  await row(page, 'i12').getByRole('button', { name: 'Actions of i12' }).click()
  await page.getByRole('dialog').getByRole('button', { name: 'Delegate' }).click()
  const dialog = page.getByRole('dialog', { name: 'Delegate i12' })
  await choose(dialog, page, 'Machine', 'desk')
  await expect(dialog).toContainText('i12 starts on desk')
  await dialog.getByRole('button', { name: 'Delegate' }).click()
  await expect(row(page, 'i12')).not.toContainText('Draft')
  await expect(row(page, 'i12').locator('[data-machine]')).toHaveText('desk')
})

test.describe('with a team whose start failed', () => {
  test.use({
    seeded: {
      profile: 'small',
      options: { edit: "update team set state='failed', fail_reason='made-up: the worktree could not be made' where intent_id=(select id from intent where no=14 and project_id=(select id from project where title='harbor'));" },
    },
  })
  test("W13: start an intent's team again", async ({ page, d }) => {
    await enter(page, d, 'harbor')
    await pick(page, 'i14')
    await expect(row(page, 'i14')).toContainText('Start failed: made-up: the worktree could not be made')
    const own = row(page, 'i14').locator('[data-act="start_again"]')
    const answered = page.waitForResponse(r => r.request().method() === 'POST' && r.url().endsWith('/start-again'))
    await own.click()
    expect((await answered).status()).toBe(200)
    await expect(row(page, 'i14').getByRole('alert')).toHaveCount(0)
  })
})

test('W14: abandon an intent', async ({ page, d }) => {
  await enter(page, d, 'harbor')
  await pick(page, 'i12')
  await act(page, 'i12', 'Abandon')
  const dialog = page.getByRole('dialog', { name: 'Abandon i12?' })
  await dialog.getByLabel('Note (optional)').fill('not needed')
  await dialog.getByRole('button', { name: 'Abandon' }).click()
  await expect(row(page, 'i12')).toHaveCount(0)
  const harbor = await project(d, 'harbor')
  expect(harbor.intents.map(i => i.no)).not.toContain(12)
})

test('W41: end a line with why; its branch is not merged, and its teamlead is told', async ({ page, d }) => {
  const { project, intent } = await idleTeamlead(d)
  type Of = { id: string; state: string; title: string; branch: string; standing?: string; purpose?: string; ended?: { by: string; why?: string } }
  const lines = async () => (await d.api.get<{ lines: Of[] }>(`/api/intents/${intent}`)).lines
  const line = (await lines()).find(l => l.state === 'open')!
  await signIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${project}/i/${intent}?view=flow`)
  const entry = page.locator(`[data-line="${line.id}"]`)
  await expect(entry.locator('[data-stands]')).toHaveAttribute('data-stands', line.standing!)
  await entry.getByRole('button').first().click()
  const strip = page.locator(`[data-picked-line="${line.id}"]`)
  for (const says of [line.title, line.branch, line.purpose!]) await expect(strip).toContainText(says)
  await strip.getByRole('button', { name: 'End this line' }).click()
  const dialog = page.getByRole('dialog', { name: `End ${line.branch}?` })
  await expect(dialog).toContainText('does not merge its branch')
  await dialog.getByLabel('Why end it').fill('we buy it instead')
  await dialog.getByRole('button', { name: 'End', exact: true }).click()
  await expect(dialog).toHaveCount(0)
  await expect(strip).toContainText(/Ended by you, .* · we buy it instead/)
  await expect(entry.locator('[data-stands]')).toHaveAttribute('data-stands', 'dropped')
  const now = (await lines()).find(l => l.id === line.id)!
  expect([now.state, now.ended!.by, now.ended!.why]).toEqual(['dropped', 'user', 'we buy it instead'])
  // Its teamlead is written to, with the reason, in the intent's conversation.
  const { messages } = await d.api.get<{ messages: { recipient: string | null; text: string }[] }>(`/api/chat?place=intent:${intent}`)
  const told = messages.filter(m => m.text.startsWith(`The user ended line ${line.id} at `))
  expect(told.map(m => [m.recipient, m.text.split('\n\n').at(-1)])).toEqual([['teamlead', 'we buy it instead']])
})

test('W15: supersede an intent', async ({ page, d }) => {
  await enter(page, d, 'harbor')
  await pick(page, 'i13')
  const before = new URL(page.url()).pathname
  const old = before.split('/').pop()!
  await act(page, 'i13', 'Supersede')
  const dialog = page.getByRole('dialog', { name: 'Supersede i13' })
  await dialog.getByLabel('Title').fill('Speed up the cache, done right')
  await dialog.getByLabel('Goal').fill('The export, as the last attempt should have been.')
  const answered = page.waitForResponse(r => r.request().method() === 'POST' && r.url().endsWith(`/api/intents/${old}/supersede`))
  await dialog.getByRole('button', { name: 'Supersede' }).click()
  const { id } = ((await (await answered).json()) as { intent: { id: string } }).intent
  expect(id).toBeTruthy()
  expect(id).not.toBe(old)
  // The new intent takes the place and the name of the one it supersedes; its address is new. All
  // at one time: picked, at its own address in the same project, and the old one's row gone.
  const intents = page.locator('[data-level="two"] [data-intent]')
  await expect(async () => {
    expect(await page.locator('[data-level="two"] .picked').allTextContents()).toEqual([expect.stringContaining('Speed up the cache, done right')])
    expect(new URL(page.url()).pathname).toBe(before.replace(old, id))
    expect(await intents.filter({ hasText: /Speed up the cache$/ }).count()).toBe(0)
  }).toPass()
})

test('W16: split an intent', async ({ page, d }) => {
  await enter(page, d, 'harbor')
  await pick(page, 'i13')
  await act(page, 'i13', 'Split')
  const dialog = page.getByRole('dialog', { name: 'Split from i13' })
  await dialog.getByLabel('Title').fill('Export the archive too')
  await dialog.getByLabel('Goal').fill('The archive is exported as well.')
  await dialog.getByRole('button', { name: 'Split' }).click()
  await expect(page.locator('[data-level="two"] .picked')).toContainText('Export the archive too')
  await expect(row(page, 'i13')).toBeVisible()
})

test("W17: mark an intent done; the service's refusal is shown in place", async ({ page, d }) => {
  // No team of the seed finishes with its intent still delegated: the page is told this one
  // finished, and the service refuses, as its records say otherwise.
  await page.route('**/api/projects/*/sidebar', r =>
    rewrite(r, body => {
      const item = body.items.find((i: { no: number }) => i.no === 13)
      item.shown = { word: 'finished' }
      item.acts = ['done']
    }),
  )
  await enter(page, d, 'harbor')
  await pick(page, 'i13')
  await row(page, 'i13').locator('[data-act="done"]').click()
  const dialog = page.getByRole('dialog', { name: 'Mark i13 done' })
  await dialog.getByRole('button', { name: 'Mark done' }).click()
  await expect(dialog.getByRole('alert')).toContainText('The team has not finished.')
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

// W6 and W17 on their way through: a copy where harbor's manager really ended (closed, its
// close delivered) and intent 1's team really finished, with unchanged answers both ways.
test.describe('accepted', () => {
  test.use({
    seeded: {
      profile: 'small',
      options: {
        edit: `
    update intent set state='delegated' where no=1 and project_id=(select id from project where title='harbor');
    update agent set state='closed',closed_generation=generation,close_outcome='{"ended":[],"alive":[],"unverifiable":[]}',launch_try=(select start_try from project where project.id=agent.project_id) where role='manager' and project_id=(select id from project where title='harbor');
    update delivery set by='human', agent_id=(select id from agent where role='manager' and project_id=(select id from project where title='harbor')),generation=(select generation from agent where role='manager' and project_id=(select id from project where title='harbor')) where rowid=(select rowid from delivery where kind='close' and agent_id in (select id from agent where project_id=(select id from project where title='harbor')) limit 1);`,
      },
    },
  })

  const restartedTest = launchTest(async ({ page, d }) => {
    await enter(page, d, 'harbor')
    const harbor = await project(d, 'harbor')
    const line = page.locator('[data-level="two"] [data-manager-line]')
    const response = page.waitForResponse(r => r.request().method() === 'POST' && r.url().endsWith('/start-again'))
    await line.getByRole('button', { name: 'Start again' }).click()
    expect((await response).status()).toBe(200)
    return async () => {
      await idleManager(d, harbor.id)
      return line
    }
  })

  restartedTest('W6: start the manager again; it comes back on its line', async ({ started: line }) => {
    await expect(line).toContainText('idle', { ignoreCase: true })
    await expect(line.getByRole('button', { name: 'Start again' })).toHaveCount(0)
  })

  test('W13: Reopen stays at the foot of an empty channel, with or without a box, and out of threads', async ({ page, d }) => {
    await page.route(u => u.pathname === '/api/chat', r => rewrite(r, body => {
      body.messages = []
      delete body.older
      delete body.newer
    }))
    await enter(page, d, 'harbor')
    await pick(page, 'i1')
    const channel = page.locator('aside').filter({ has: page.locator('[data-conversation-title]') })
    const reopen = channel.getByRole('button', { name: 'Reopen' })
    const box = channel.locator('[data-composer]')
    const gaps = () => reopen.evaluate(button => {
      const column = button.closest('aside')!
      const bar = button.parentElement!.getBoundingClientRect()
      const input = column.querySelector('[data-composer]')?.getBoundingClientRect()
      return {
        between: Math.round((input?.top ?? bar.bottom) - bar.bottom),
        below: Math.round(column.getBoundingClientRect().bottom - (input ?? bar).bottom),
      }
    })
    await expect(channel.locator('[data-conversation-list]')).toHaveAttribute('data-count', '0')
    await expect(box).toBeVisible()
    await expect.poll(gaps).toEqual({ between: 0, below: 0 })

    await row(page, 'i1').locator('[data-act=done]').click()
    await page.getByRole('dialog').getByRole('button', { name: 'Mark done' }).click()
    await expect(box).toHaveCount(0)
    await expect.poll(gaps).toEqual({ between: 0, below: 0 })

    await page.unrouteAll({ behavior: 'ignoreErrors' })
    await page.reload()
    await channel.locator('[data-reply]').first().click()
    await expect(channel.locator('[data-back]')).toBeVisible()
    await expect(channel.locator('[data-conversation-list] [data-message]').first()).toBeVisible()
    await expect(reopen).toHaveCount(0)
    await expect(box).toHaveCount(0)
  })

  test('W13: reopen a done intent from its channel and continue writing there', async ({ page, d }) => {
    await enter(page, d, 'harbor')
    await pick(page, 'i1')
    const line = row(page, 'i1')
    const channel = page.locator('aside').filter({ has: page.locator('[data-conversation-title]') })
    const reopen = channel.getByRole('button', { name: 'Reopen' })
    const box = channel.locator('[data-box]')
    const dialog = page.getByRole('dialog')
    await expect(box).toBeEditable()
    await expect(reopen).toBeVisible()
    await expect(line.locator('[data-act]')).toHaveText('Mark done')
    await line.getByRole('button', { name: 'Actions of i1' }).click()
    await page.locator('[data-slot=popover-content]').getByRole('button', { name: 'Reopen' }).click()
    await page.getByRole('dialog', { name: 'Reopen i1' }).getByRole('button', { name: 'Cancel' }).click()
    await line.locator('[data-act=done]').click()
    await dialog.getByRole('button', { name: 'Mark done' }).click()
    await expect(box).toHaveCount(0)
    await page.getByRole('button', { name: /ended/i }).click()
    await expect(page.locator('[data-ended] [data-intent="i1"] [data-act]')).toHaveText('Reopen')
    await expect(page.locator('[data-handoff=team]')).toBeVisible()
    await reopen.click()
    const response = page.waitForResponse(r => r.request().method() === 'POST' && r.url().endsWith('/start-again'))
    await dialog.getByRole('button', { name: 'Reopen' }).click()
    const result = await response
    expect(result.request().postDataJSON()).toEqual({ reopen: {} })
    expect(result.status()).toBe(200)
    await expect(line.filter({ hasText: 'Under way' })).toHaveCount(1)
    await expect(page.locator('[data-handoff=team]')).toHaveCount(0)
    await expect(reopen).toHaveCount(0)
    await expect(box).toBeEditable()
  })

  test('W17: mark an intent done; it leaves the intents under way for the ended ones', async ({ page, d }) => {
    await enter(page, d, 'harbor')
    await pick(page, 'i1')
    await row(page, 'i1').locator('[data-act=done]').click()
    const response = page.waitForResponse(r => r.request().method() === 'POST' && r.url().endsWith('/done'))
    await page.getByRole('dialog').getByRole('button', { name: 'Mark done' }).click()
    expect((await response).status()).toBe(200)
    await expect(row(page, 'i1')).toHaveCount(0)
    await page.getByRole('button', { name: /ended/i }).click()
    await expect(page.locator('[data-ended] [data-intent="i1"]')).toContainText('Done')
  })
})

// An ended manager elsewhere. Its current machine is offline so even a
// natural close cannot be reclaimed before the user opens the dialog.
for (const state of ['removed', 'natural', 'stopped']) {
  const removed = state === 'removed'
  const stopped = state === 'stopped'
  test.describe(`manager ${state}`, () => {
    const previous = 'a33a0393-0872-47d8-9537-e8bdc40a7ccc'
    test.use({
      seeded: {
        profile: 'small',
        options: {
          edit: `
            insert into machine(id,created_at,updated_at,name,state,command_table,heard_at)
              select '${previous}',created_at,updated_at,'previous','${removed ? 'removed' : 'active'}',
              '5e14ab42-8b42-4f10-995e-d5b8bb3c1f8d',created_at from machine where local=1;
            insert into manager_move(agent_id,next_generation,old_machine_id)
              select id,generation+1,machine_id from agent where role='manager' and project_id=(select id from project where title='harbor');
            update agent set machine_id='${previous}',generation=generation+1,state='${stopped ? 'stopped' : 'closed'}',
              closed_generation=${stopped ? 'NULL' : 'generation+1'},start_error=${stopped ? "'failed'" : 'NULL'},
              close_outcome=${removed || stopped ? 'NULL' : `'{"ended":[],"alive":[],"unverifiable":[]}'`},
              launch_try=(select start_try from project where project.id=agent.project_id)
              where role='manager' and project_id=(select id from project where title='harbor');`,
        },
      },
    })
    test('W2a shows the destination and the next start before moving', async ({ page, d }) => {
      const harbor = await project(d, 'harbor')
      const path = `/api/projects/${harbor.id}`
      const current = async () => (await d.api.get<{ manager: { machine: string; generation: number } }>(path)).manager
      const before = await current()
      const { this: desk } = await d.api.get<{ this: string }>('/api/machines')
      await page.route('**/api/machines', r => rewrite(r, body => {
        const ready = body.items.find((m: { id: string }) => m.id === desk)
        body.items.push(
          { ...ready, id: 'new', name: 'new', connected: false, ever_connected: false },
          { ...ready, id: 'cut', name: 'offline', connected: false, ever_connected: true, heard_at_ms: 123 },
          { ...ready, id: 'empty', name: 'empty', harnesses: [] },
        )
      }))
      await enter(page, d, 'harbor')
      await page.getByRole('button', { name: 'Project menu' }).click()
      await page.getByRole('button', { name: 'Project settings' }).click()
      const open = page.getByRole('button', { name: 'Change machine' })
      await open.click()
      const move = page.getByRole('dialog', { name: 'Manager’s machine' })
      const submit = move.getByRole('button', { name: 'Move manager' })
      await expect(submit).toBeDisabled()
      await move.getByRole('combobox').click()
      for (const name of [/new · not connected yet/, /offline · cut off since/, /empty · Add .* on empty before moving the manager/]) {
        await expect(page.getByRole('option', { name })).toBeDisabled()
      }
      if (removed) await expect(page.getByRole('option', { name: /previous/ })).toHaveCount(0)
      else await expect(page.getByRole('option', { name: /previous/ })).toBeDisabled()
      await page.getByRole('option', { name: 'desk', exact: true }).click()
      await expect(move).toContainText('The manager will start on desk with a new conversation. It keeps its place and its tasks and does not remember what was said.')
      await expect(move).toContainText('Work that hasn’t been pushed stays on previous.')
      if (stopped) {
        await expect(move).toContainText('Moving or closing the manager afterwards won’t end processes left on previous. End them from the previous machine card, or close the manager before moving.')
      } else {
        await expect(move).not.toContainText('processes left')
      }
      await expect(move).toContainText(removed || stopped ? 'Start the manager again after the move.' : 'The manager will start automatically.')
      await move.getByRole('button', { name: 'Cancel' }).click()
      expect(await current()).toMatchObject({ machine: previous, generation: before.generation })
      await open.click()
      await move.getByRole('combobox').click()
      await page.getByRole('option', { name: 'desk', exact: true }).click()
      const posted = page.waitForResponse(r => r.request().method() === 'POST' && r.url().endsWith('/manager-machine'))
      await submit.click()
      expect((await posted).status()).toBe(200)
      await expect(move).toBeHidden()
      expect((await current()).machine).toBe(desk)
      if (removed || stopped) {
        expect((await current()).generation).toBe(before.generation)
        await page.keyboard.press('Escape')
        await expect(page.locator('[data-level="two"] [data-manager-line]').getByRole('button', { name: 'Start again' })).toBeVisible()
      } else {
        await expect.poll(async () => (await current()).generation).toBe(before.generation + 1)
      }
      await page.unrouteAll({ behavior: 'ignoreErrors' })
    })
  })
}
