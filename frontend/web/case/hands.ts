import { expect, type Locator, type Page } from '@playwright/test'

/** What both tests act on. */
export function hands(page: Page) {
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
    await left.getByRole('button', { name: 'Project menu' }).click()
    await page.getByRole('button', { name: 'Project settings' }).click()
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
    await page.getByRole('button', { name: 'Delegate' }).last().click()
    await choose(dialog(`Delegate ${name}`), 'Machine', machine)
    await dialog(`Delegate ${name}`).getByRole('button', { name: 'Delegate' }).click()
    await expect(left.locator(`[data-intent="${name}"] [data-machine]`)).toHaveText(machine)
  }
  return { left, right, dialog, card, choose, project, delegate }
}
