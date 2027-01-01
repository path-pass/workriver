// A project's manager view (page.md 6.1): the manager's line by 5.3's table and its output, as
// for an agent of an intent, with "start again" (W6) while it is stopped or closed, running or
// closed as the project's read carries it; a project with no intent under way and none ended
// says how one starts.
import { writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { expect, idleManager, launchTest, test } from './fixtures'
import { project, signIn } from './daemon'

interface Project {
  id: string
  title: string
  manager: { harness: string; model: string | null }
  lead: { harness: string; model: string | null }
}

// A copy where harbor's manager really ended (closed, its close delivered), as writes.spec has it.
test.describe('closed', () => {
  test.use({
    seeded: {
      profile: 'small',
      options: {
        edit: `
    update agent set state='closed',closed_generation=generation,close_outcome='{"ended":[],"alive":[],"unverifiable":[]}',launch_try=(select start_try from project where project.id=agent.project_id) where role='manager' and project_id=(select id from project where title='harbor');
    update delivery set by='human', agent_id=(select id from agent where role='manager' and project_id=(select id from project where title='harbor')),generation=(select generation from agent where role='manager' and project_id=(select id from project where title='harbor')) where rowid=(select rowid from delivery where kind='close' and agent_id in (select id from agent where project_id=(select id from project where title='harbor')) limit 1);`,
      },
    },
  })

  const restartedTest = launchTest(async ({ page, d }) => {
    const harbor = await project(d, 'harbor')
    await signIn(page, d)
    await page.goto(`${d.origin}/p/${harbor.id}?view=manager`)
    const view = page.locator('[data-manager]')
    await expect(view.locator('[data-act="startAgain"]')).toBeVisible()
    const answered = page.waitForResponse(r => r.request().method() === 'POST' && r.url().endsWith('/start-again'))
    await view.locator('[data-act="startAgain"]').click()
    expect((await answered).status()).toBe(200)
    return async () => {
      await idleManager(d, harbor.id)
      return view
    }
  })

  restartedTest("the closed manager's line, which the project's read carries, has W6; started, it shows idle and no W6", async ({ started: view }) => {
    // The button pressed keeps its place while it has the focus (page.md 10).
    await view.locator('[data-pick]').focus()
    await expect(view.locator('[data-act="startAgain"]')).toHaveCount(0)
  })
})

test('a new project: "no intents started yet"; the first launch makes its folders and the manager goes idle', async ({ page, d }) => {
  const ps = await d.api.get<{ items: Project[] }>('/api/projects')
  const like = ps.items[0]!
  const made = (await d.api.post<{ project: Project }>('/api/projects', { title: 'empty-one', manager: like.manager, lead: like.lead })).body.project
  await signIn(page, d)
  await page.goto(`${d.origin}/p/${made.id}`)
  await expect(page.locator('[data-no-intents]')).toHaveText('No intents started yet: start one from the to-dos, or tell the manager what you want in the conversation.')
  await page.goto(`${d.origin}/p/${made.id}?view=manager`)
  const view = page.locator('[data-manager]')
  const state = view.locator('[data-says]')
  // A fast start can be idle before the page first reads it.
  let says = ''
  await expect.poll(async () => (says = await state.innerText())).toMatch(/^(idle since|stopped)/)
  // once: what passed above.
  expect(says).toMatch(/^idle since/)
  await expect(page.locator('[data-level="two"] [data-manager-line]')).toContainText('idle since')
  await expect(view.locator('[data-start]')).toHaveText('start 1')
  await expect(view.locator('[data-act="startAgain"]')).toHaveCount(0)
  // A project that has intents does not say it.
  const harbor = await project(d, 'harbor')
  await page.goto(`${d.origin}/p/${harbor.id}`)
  await expect(page.locator('[data-open-todos], [data-todos]').first()).toBeVisible()
  await expect(page.locator('[data-no-intents]')).toHaveCount(0)
})

test("a message that waits for the manager in a task's thread opens there, with that task's panel", async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  await idleManager(d, harbor.id)
  const post = async (body: object) => {
    const r = await d.api.post<{ message: { id: string } }>('/api/chat/post', { to: 'manager', ...body })
    expect(r.status).toBe(200)
    return r.body.message.id
  }
  // A turn that runs until stopped: the next message waits.
  await post({ place: `project:${harbor.id}`, text: 'hold' })
  const intent = harbor.intent(13).id
  const { items } = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/intents/${intent}/tasks`)
  const task = items.find(t => t.no === 2)!.id
  const root = (await d.api.get<{ task: { thread_root: string } }>(`/api/tasks/${task}`)).task.thread_root
  const m = await post({ place: `intent:${intent}`, root, text: 'in the thread of a task' })
  await signIn(page, d)
  await page.goto(`${d.origin}/p/${harbor.id}?view=manager`)
  await page.locator('[data-manager] [data-act="waiting"]').click()
  await page.locator(`[data-wait-of="${m}"] button`).first().click()
  await expect(page.locator(`aside [data-message="${m}"][data-at]`)).toBeVisible()
  await expect(page).toHaveURL(`${d.origin}/p/${harbor.id}/i/${intent}?task=${task}#m-${m}`)
})

test.describe('a failed first launch', () => {
  test.use({ seeded: { profile: 'empty', options: {} } })

  test('a file in place of the projects directory leaves the manager stopped with the path and W6', async ({ page, d }) => {
    const path = join(d.data, 'projects')
    writeFileSync(path, '', { flag: 'wx' })
    const model = { harness: 'claude', model: null }
    const made = (await d.api.post<{ project: Project }>('/api/projects', { title: 'blocked', manager: model, lead: model })).body.project
    await signIn(page, d)
    await page.goto(`${d.origin}/p/${made.id}?view=manager`)
    const view = page.locator('[data-manager]')
    const state = view.locator('[data-says]')
    let says = ''
    await expect.poll(async () => (says = await state.innerText())).toMatch(/^(idle since|stopped)/)
    // once: what passed above.
    expect(says).toContain(`stopped: ${path} must be a directory`)
    await expect(page.locator('[data-level="two"] [data-manager-line]')).toContainText(path)
    await expect(view.locator('[data-act="startAgain"]')).toBeVisible()
  })
})
