// An intent's code (page.md 5.2, 21.7's P4), on `small` with a git repository made for one of
// its lines (code.ts): the line is read once when shown and again only on "read again"; the
// tree and the diff; a long line scrolls the diff sideways; a commit picked; picked lines into
// the conversation's box, by the pointer and by the keyboard.
import type { Page } from '@playwright/test'
import { signIn, type Daemon } from './daemon'
import { codeLine, makeRepository, type CodeLine } from './code'
import { expect, settled, test } from './fixtures'

async function openCode(page: Page, d: Daemon): Promise<{ c: CodeLine; reads: string[] }> {
  const c = await codeLine(d, d.data)
  makeRepository(c)
  const reads: string[] = []
  page.on('request', r => r.url().includes(`/api/lines/${c.line}/diff`) && reads.push(r.url()))
  await signIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${c.project}/i/${c.intent}?view=code`)
  await expect(page.locator(`[data-code="${c.line}"] [data-diff-file]`).first()).toBeVisible()
  return { c, reads }
}

const lineOf = (page: Page, text: string) => page.locator('[data-line]').filter({ has: page.locator(`span:text-is("${text}")`) }).first()

test('a line is read once when shown and again only on "read again"; its tree, its diff, a long line scrolling it sideways', async ({ page, d }) => {
  const { c, reads } = await openCode(page, d)
  await settled(page)
  expect(reads).toHaveLength(1)
  await expect(page.locator('[data-line-picker]')).toHaveValue(c.line)
  expect(await page.locator('[data-file-row]').evaluateAll(rs => rs.map(r => r.getAttribute('data-file-row')))).toEqual(['docs/gone.md', 'src/app.ts', 'src/new.ts', 'img.bin'])
  await expect(page.locator('[data-note="binary"]')).toHaveCount(1)
  const scroller = page.locator('[data-diff-list] [data-virtuoso-scroller]')
  expect(await scroller.evaluate(s => s.scrollWidth > s.clientWidth + 1000)).toBe(true)
  // Rows are one line each: never wrapped.
  expect(await page.locator('[data-line]').first().evaluate(l => l.getBoundingClientRect().height)).toBe(20)
  await page.locator('[data-read-again]').click()
  await expect.poll(() => reads.length).toBe(2)
  await settled(page)
  expect(reads).toHaveLength(2)
})

test('a commit picked shows its own change; the tree puts the diff at a file', async ({ page, d }) => {
  const { reads } = await openCode(page, d)
  const commits = page.locator('[data-commit-picker] option')
  await expect(commits).toHaveCount(3)
  await page.locator('[data-commit-picker]').selectOption({ index: 1 })
  await expect(page.locator('[data-diff-file]')).toHaveCount(2)
  expect(await page.locator('[data-diff-file]').evaluateAll(fs => fs.map(f => f.getAttribute('data-diff-file')))).toEqual(['docs/gone.md', 'img.bin'])
  expect(reads.at(-1)).toContain('commit=')
  await page.locator('[data-commit-picker]').selectOption({ index: 0 })
  await page.locator('[data-file-row="src/new.ts"] button').first().click()
  await expect(page.locator('[data-diff-file="src/new.ts"]')).toBeInViewport()
  await expect(page.locator('[data-file-row="src/new.ts"]')).toHaveClass(/picked/)
})

test('picked lines go into the conversation’s box as text, by the pointer and by the keyboard', async ({ page, d, browserName }) => {
  await openCode(page, d)
  const box = page.locator('[data-box]')
  await expect(box).toBeVisible()
  // The pointer: lines far down the diff, reached through the tree.
  await page.locator('[data-file-row="src/new.ts"] button').first().click()
  await lineOf(page, 'export const added = 1').locator('[data-gutter]').click()
  await expect(page.locator('[data-picked]')).toHaveCount(1)
  await page.locator('[data-pick-actions]').getByRole('button', { name: 'Add to message' }).click()
  await expect(box).toHaveValue('`src/new.ts` L1\n```ts\nexport const added = 1\n```')
  await expect(box).toBeFocused()
  await expect(page.locator('[data-picked]')).toHaveCount(0)
  await box.fill('')
  // The keyboard: the numbers are one tab stop; arrows, Shift+arrow, Tab to the pick's buttons.
  await page.locator('[data-file-row="src/app.ts"] button').first().click()
  await lineOf(page, 'export const old2 = 2').locator('[data-gutter]').focus()
  await page.keyboard.press('Enter')
  await page.keyboard.press('Shift+ArrowDown')
  await expect(page.locator('[data-picked]')).toHaveCount(2)
  // WebKit on macOS moves to a button by Option+Tab, as Safari does unless told otherwise.
  await page.keyboard.press(browserName === 'webkit' ? 'Alt+Tab' : 'Tab')
  await expect(page.getByRole('button', { name: 'Add to message' })).toBeFocused()
  await page.keyboard.press('Enter')
  await expect(box).toHaveValue('`src/app.ts` L3-4 (removed)\n```diff\n-export const old2 = 2\n-export const old3 = 3\n```')
})
