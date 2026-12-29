// An intent's code (page.md 5.2, 21.7's P4), on `small` with a git repository made for one of
// its lines (code.ts): the line is read once when shown and again only on "read again", newer
// code that arrives being said and moving nothing; the tree and the diff; a long line scrolls
// the diff sideways; a commit picked; a file alone; lines between hunks and a file whole from
// one read; word marks; picked lines into the conversation's box, by the pointer and by the
// keyboard.
import type { Locator, Page } from '@playwright/test'
import type { LineCode } from '../src/next/api/wire'
import { signIn, type Daemon } from './daemon'
import { codeLine, commitMore, copied, makeRepository, type CodeLine } from './code'
import { expect, settled, test } from './fixtures'
import { moved, places } from './still'

test.use({ seeded: { profile: 'small', options: { before: makeRepository } } })

async function openCode(page: Page, d: Daemon): Promise<{ c: CodeLine; reads: string[]; wholes: string[] }> {
  const c = codeLine(d.data)
  await copied(d, c)
  const reads: string[] = []
  const wholes: string[] = []
  page.on('request', r => r.url().includes(`/api/lines/${c.line}/diff`) && reads.push(r.url()))
  page.on('request', r => r.url().includes(`/api/lines/${c.line}/whole`) && wholes.push(r.url()))
  await signIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${c.project}/i/${c.intent}?view=code`)
  await expect(page.locator(`[data-code="${c.line}"] [data-diff-file]`).first()).toBeVisible()
  return { c, reads, wholes }
}

/** The diff's first line whose code (its second child) is `text`. */
const lineOf = (page: Page, text: string) =>
  page
    .locator('[data-line]')
    .filter({ has: page.locator(':scope > span', { hasText: new RegExp(`^${text.replace(/[.*+?^${}()|[\]\\/]/g, '\\$&')}$`) }) })
    .first()

test('a line is read once when shown and again only on "read again"; its tree, its diff, a long line scrolling it sideways', async ({ page, d }) => {
  const { c, reads } = await openCode(page, d)
  await settled(page)
  expect(reads).toHaveLength(1)
  await expect(page.locator('[data-line-picker]')).toHaveValue(c.line)
  await expect.poll(() => page.locator('[data-file-row]').evaluateAll(rs => rs.map(r => r.getAttribute('data-file-row')))).toEqual(['docs/gone.md', 'src/app.ts', 'src/big.ts', 'src/long.ts', 'src/mid.ts', 'src/new.ts', 'img.bin'])
  await expect(page.locator('[data-note="binary"]')).toHaveCount(1)
  const scroller = page.locator('[data-diff-list] [data-virtuoso-scroller]')
  await expect.poll(() => scroller.evaluate(s => s.scrollWidth > s.clientWidth + 1000)).toBe(true)
  // Rows are one line each: never wrapped.
  await expect.poll(() => page.locator('[data-line]').first().evaluate(l => l.getBoundingClientRect().height)).toBe(20)
  await page.locator('[data-read-again]').click()
  await expect.poll(() => reads.length).toBe(2)
  await settled(page)
  expect(reads).toHaveLength(2)
})

test.describe('a line whose code has not arrived', () => {
  test.use({ seeded: { profile: 'small', options: {} } })

  test('shows it by itself once it has', async ({ page, d }) => {
    const c = codeLine(d.data)
    await signIn(page, d)
    await page.goto(`${new URL(page.url()).origin}/p/${c.project}/i/${c.intent}?view=code`)
    await expect(page.locator(`[data-code="${c.line}"] [data-no-code-yet]`)).toHaveText('No code has arrived yet.')
    makeRepository(d.data)
    // Its machine is given its lines again, and looks.
    await d.bounce()
    await expect(page.locator(`[data-code="${c.line}"] [data-diff-file]`).first()).toBeVisible({ timeout: 30_000 })
  })
})

test('newer code that arrives while the reader is in it moves nothing, and is shown on "read again"', async ({ page, d }) => {
  const { c, reads } = await openCode(page, d)
  await settled(page)
  const view = page.locator(`[data-code="${c.line}"]`)
  const hint = view.locator('[data-code-hint]')
  // In the middle of the list, with a line picked.
  await view.locator('[data-diff-list] [data-virtuoso-scroller]').evaluate(s => s.scrollTo({ top: 1_000 }))
  const line = view.locator('[data-line] [data-gutter]').nth(12)
  await line.click()
  await expect(view.locator('[data-picked]')).toHaveCount(1)
  const picked = await view.locator('[data-picked]').textContent()
  await expect(hint).toHaveText('')
  const before = await places(view)
  // Its machine is given its lines again, and looks.
  await d.bounce(() => void commitMore(c, 'later.ts', 'export const later = 1\n'))
  await expect(hint).toHaveText('Newer code has arrived.', { timeout: 30_000 })
  await settled(page)
  await expect.poll(() => moved(view, before)).toEqual([])
  await expect(view.locator('[data-picked]')).toHaveText(picked!)
  expect(reads).toHaveLength(1)
  await expect(view.locator('[data-file-row="later.ts"]')).toHaveCount(0)
  await view.locator('[data-read-again]').click()
  await expect(view.locator('[data-file-row="later.ts"]')).toBeVisible()
  await expect(hint).toHaveText('')
  expect(reads).toHaveLength(2)
})

for (const [lang, newer, cut] of [
  ['en', 'Newer code has arrived.', /^desk cut off since /],
  ['zh-CN', '有较新的代码传来。', /^desk 从 .+ 起断线/],
  ['ja', '新しいコードが届きました。', /^desk は .+ から切断中/],
] as const)
  test(`at 320 px what is said of the code has a line of its own: nothing said, a word or a long sentence, one height, and "read again" on the page (${lang})`, async ({ page, d }) => {
    await page.addInitScript(l => localStorage.setItem('workriver.lang', l), lang)
    // What the service says of the code from now on: its own answer, changed.
    let change = (it: LineCode): LineCode => it
    await page.route('**/api/lines/*/code', async r => {
      const got = await r.fetch()
      await r.fulfill({ response: got, json: change((await got.json()) as LineCode) })
    })
    const { c } = await openCode(page, d)
    await page.setViewportSize({ width: 320, height: 700 })
    const view = page.locator(`[data-code="${c.line}"]`)
    const hint = view.locator('[data-code-hint]')
    const box = async (of: Locator) => (await of.boundingBox())!
    /** Where the line, "read again" and the code under them are, once the service says this. */
    const says = async (words: string | RegExp, to: typeof change) => {
      change = to
      await page.reload()
      await page.locator('[data-width="narrow"] > nav button').nth(1).click()
      await expect(view.locator('[data-diff-file]').first()).toBeAttached()
      await expect(hint).toHaveText(words)
      await settled(page)
      return Promise.all(['[data-read-at]', '[data-read-again]', '[data-diff-file]'].map(async s => (({ x, y }) => ({ s, x, y }))(await box(view.locator(s).first()))))
    }
    const quiet = await says('', it => it)
    // once: boxes of a settled page, compared with each other.
    const [at, again] = [await box(view.locator('[data-read-at]')), await box(view.locator('[data-read-again]'))]
    expect(at.x).toBeGreaterThanOrEqual(0)
    expect(at.x + at.width).toBeLessThanOrEqual(again.x)
    expect(again.x + again.width).toBeLessThanOrEqual(320)
    const newerCode = (it: LineCode): LineCode => ({ ...it, copy: { state: 'held', pair: 'another', current: true } })
    const cutOff = (it: LineCode): LineCode => ({ ...it, machine: { ...it.machine!, link: { state: 'cut_off', since_ms: Date.now() } } })
    for (const [words, to] of [[newer, newerCode], [cut, cutOff]] as const) {
      // once: `says` reads them once the page has settled on these words.
      expect((await says(words, to)).map(b => [b.s, b.y])).toEqual(quiet.map(b => [b.s, b.y]))
      // once: the same settled page.
      const said = await box(hint)
      expect(said.width).toBeGreaterThan(120)
      expect(said.x + said.width).toBeLessThanOrEqual(320)
      expect(said.y + said.height).toBeLessThanOrEqual(again.y)
    }
  })

test('a commit picked shows its own change; the tree shows a file alone, "all files" the list back at it', async ({ page, d }) => {
  const { reads } = await openCode(page, d)
  const commits = page.locator('[data-commit-picker] option')
  await expect(commits).toHaveCount(3)
  await page.locator('[data-commit-picker]').selectOption({ index: 1 })
  await expect(page.locator('[data-diff-file]')).toHaveCount(2)
  await expect.poll(() => page.locator('[data-diff-file]').evaluateAll(fs => fs.map(f => f.getAttribute('data-diff-file')))).toEqual(['docs/gone.md', 'img.bin'])
  expect(reads.at(-1)).toContain('commit=')
  await page.locator('[data-commit-picker]').selectOption({ index: 0 })
  await page.locator('[data-file-row="src/new.ts"] button').first().click()
  await expect(page.locator('[data-alone="src/new.ts"]')).toBeVisible()
  await expect(page.locator('[data-file-of]')).toHaveText('7 of 7')
  await expect(page.locator('[data-file-row="src/new.ts"]')).toHaveClass(/picked/)
  await page.locator('[data-all-files]').click()
  await expect(page.locator('[data-alone]')).toHaveCount(0)
  await expect(page.locator('[data-diff-list] [data-diff-file="src/new.ts"]')).toBeInViewport()
})

test('a file alone: lines between hunks from one read, "show 20", the whole file, word marks; J / K to the next and previous file', async ({ page, d }) => {
  const { wholes } = await openCode(page, d)
  await page.locator('[data-file-row="src/long.ts"] button').first().click()
  const alone = page.locator('[data-alone="src/long.ts"]')
  await expect(alone).toBeVisible()
  const gap = alone.locator('[data-gap="1"]')
  await expect(gap).toHaveAttribute('data-hidden', '490')
  expect(wholes).toHaveLength(0)
  await gap.locator('[data-show="top"]').click()
  // The lines shown push the gap down, and the list draws only what is near the view: the reader scrolls to it.
  const scroller = alone.locator('[data-virtuoso-scroller]')
  await expect
    .poll(async () => {
      if ((await gap.count()) === 0) await scroller.evaluate(s => void (s.scrollTop += 60))
      return gap.evaluateAll(gs => gs[0]?.getAttribute('data-hidden') ?? null)
    })
    .toBe('470')
  await expect(lineOf(page, 'export const v26 = 26')).toBeVisible()
  await gap.locator('[data-show="all"]').click()
  await expect(alone.locator('[data-gap="1"]')).toHaveCount(0)
  // The gap below the last hunk, its count known once the file is read whole (490 lines further down).
  await expect
    .poll(async () => {
      await scroller.evaluate(s => (s.scrollTop = s.scrollHeight))
      return alone.locator('[data-gap="2"]').count()
    })
    .toBe(1)
  await expect(alone.locator('[data-gap="2"]')).toHaveText(/97 lines not shown/)
  await alone.locator('[data-whole="true"]').click()
  await expect(alone.locator('[data-gap]')).toHaveCount(0)
  await expect(alone.locator('[data-diff-list]')).toHaveAttribute('data-rows', '602')
  expect(wholes).toHaveLength(1)
  expect(wholes[0]).toContain('path=src%2Flong.ts')
  // The changed words marked, all as text; the code is not coloured (decided 2026-12-11).
  await scroller.evaluate(s => (s.scrollTop = 0))
  const changed = lineOf(page, 'export const v3 = 3 // now')
  await expect.poll(() => changed.locator('[data-word]').allTextContents().then(t => t.join(''))).toBe(' // now')
  await page.keyboard.press('j')
  await expect(page.locator('[data-alone="src/mid.ts"]')).toBeVisible()
  await page.keyboard.press('k')
  await page.keyboard.press('k')
  await expect(page.locator('[data-alone="src/big.ts"]')).toBeVisible()
  await page.locator('[data-all-files]').click()
})

test('after a gap is shown, a far jump lands where it was put: the list keeps its whole height while its rows are exchanged', async ({ page, d }) => {
  await openCode(page, d)
  await page.locator('[data-file-row="src/long.ts"] button').first().click()
  const alone = page.locator('[data-alone="src/long.ts"]')
  const gap = alone.locator('[data-gap="1"]')
  // The gap's row in the list: the first line it shows takes that row's place.
  const index = await gap.evaluate(g => g.closest('[data-index]')!.getAttribute('data-index'))
  await gap.locator('[data-show="all"]').click()
  await expect(gap).toHaveCount(0)
  // The first shown line has the focus, as the gap's button had.
  await expect.poll(() => alone.locator('[data-diff-list]').evaluate(() => document.activeElement?.closest('[data-index]')?.getAttribute('data-index') ?? null)).toBe(index)
  const scroller = alone.locator('[data-virtuoso-scroller]')
  const rows = Number(await alone.locator('[data-diff-list]').getAttribute('data-rows'))
  // One jump to the end, written once.
  await scroller.evaluate(s => (s.scrollTop = s.scrollHeight - s.clientHeight))
  // The list's last row is drawn, its bottom at the bottom of the list's view.
  await expect
    .poll(() =>
      scroller.evaluate((s, last) => {
        const row = s.querySelector(`[data-index="${last}"]`)
        if (row === null) return null
        return Math.round(row.getBoundingClientRect().bottom - (s.getBoundingClientRect().top + s.clientTop + s.clientHeight))
      }, rows - 1),
    )
    .toBe(0)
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
