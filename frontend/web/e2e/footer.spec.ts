// The left column's footer (page.md 4) has one height and its two buttons one place, whatever it
// says: the words of a trouble take the room that is left and are cut there, whole one act away;
// their number is never cut. The buttons' own edges are compared, in one page as the service's
// numbers change: an edge that moves loses the press that is on it.
// How much of the words shows depends on the machine's fonts, so no width of theirs is asserted.
import type { Locator, Page } from '@playwright/test'
import type { ProjectList } from '../src/next/api/wire'
import { project, signIn, type Daemon } from './daemon'
import { expect, test } from './fixtures'

const LANGS = {
  en: {
    machines: 'Machines',
    settings: 'Settings',
    cutOff: ['· 1 cut off', '· 12 cut off'],
    signedOut: ['· 1 sign-in expired', '· 12 sign-ins expired'],
    troubled: ['· 1 with problems', '· 12 with problems'],
    unconnected: ['· 1 not connected yet', '· 12 not connected yet'],
  },
  'zh-CN': {
    machines: '机器',
    settings: '设置',
    cutOff: ['· 1 台断线', '· 12 台断线'],
    signedOut: ['· 1 台登录过期', '· 12 台登录过期'],
    troubled: ['· 1 台有问题', '· 12 台有问题'],
    unconnected: ['· 1 台还没连上', '· 12 台还没连上'],
  },
  ja: {
    machines: 'マシン',
    settings: '設定',
    cutOff: ['· 1 台が切断中', '· 12 台が切断中'],
    signedOut: ['· 1 台のサインインが期限切れ', '· 12 台のサインインが期限切れ'],
    troubled: ['· 1 台に問題あり', '· 12 台に問題あり'],
    unconnected: ['· 1 台がまだ接続されていません', '· 12 台がまだ接続されていません'],
  },
}
type Counts = Pick<ProjectList, 'signed_out_machines' | 'cut_off_machines' | 'troubled_machines' | 'unconnected_machines'>
const none: Counts = { signed_out_machines: 0, cut_off_machines: 0, troubled_machines: 0, unconnected_machines: 0 }
/** Each kind of words, and the service's numbers that lead to it. */
const KINDS = {
  cutOff: (n: number) => ({ cut_off_machines: n, troubled_machines: n }),
  signedOut: (n: number) => ({ signed_out_machines: n, troubled_machines: n }),
  troubled: (n: number) => ({ cut_off_machines: n, signed_out_machines: n, troubled_machines: n }),
  unconnected: (n: number) => ({ unconnected_machines: n }),
}

/** The row's height, and the boxes of the two buttons and of the label "machines", from its left edge. */
const drawn = (page: Page) =>
  page.locator('[data-footer]').evaluate(row => {
    const at = row.getBoundingClientRect()
    const box = (el: Element) => {
      const b = el.getBoundingClientRect()
      return [b.left - at.left, b.right - at.left, b.top - at.top, b.bottom - at.top].map(Math.round)
    }
    const [machines, settings] = row.querySelectorAll('button')
    return { height: Math.round(at.height), machines: box(machines!), label: box(row.querySelector('.picked-title')!), settings: box(settings!) }
  })

/** The number's own text is whole, after the label and before the settings; the words after it are cut with "…". */
const words = (page: Page) =>
  page.locator('[data-trouble]').evaluate(el => {
    const [number, rest] = el.children
    const range = document.createRange()
    range.selectNodeContents(number!)
    const [text, box] = [range.getBoundingClientRect(), number!.getBoundingClientRect()]
    const row = el.closest('[data-footer]')!
    const [machines, settings] = [...row.querySelectorAll('button')].map(b => b.getBoundingClientRect())
    const label = row.querySelector('.picked-title')!.getBoundingClientRect()
    const style = getComputedStyle(rest!)
    return {
      number: text.left >= label.right && text.right <= box.right + 0.5 && text.right <= machines!.right && machines!.right <= settings!.left,
      whole: [number!.scrollWidth <= number!.clientWidth, getComputedStyle(number!).overflow],
      lines: Math.round(box.height / parseFloat(getComputedStyle(number!).lineHeight)),
      cut: [style.overflow, style.textOverflow],
    }
  })
const RULE = { number: true, whole: [true, 'visible'], lines: 1, cut: ['hidden', 'ellipsis'] }
const WIDE = '[data-footer] { letter-spacing: 0.12em }'

/** The page in `lang`, whose machines are counted as `say` was last told, brought by a live update. */
async function counted(page: Page, d: Daemon, lang: string) {
  let now = none
  await page.route(u => u.pathname === '/api/projects', async r => {
    const answer = await r.fetch()
    await r.fulfill({ response: answer, json: { ...((await answer.json()) as ProjectList), ...now } })
  })
  await page.addInitScript(lang => localStorage.setItem('workriver.lang', lang), lang)
  await signIn(page, d)
  await expect(page.locator('[data-footer]')).toBeVisible()
  const { id } = await project(d, 'harbor')
  return async (counts: Partial<Counts>, text: string | null) => {
    now = { ...none, ...counts }
    // A new draft is told to every open page, which reads the projects again.
    expect((await d.api.post(`/api/projects/${id}/intents`, { title: 'a draft', goal: 'tells the page' })).status).toBe(200)
    if (text === null) await expect(page.locator('[data-trouble]')).toHaveCount(0)
    else await expect(page.locator('[data-trouble]')).toHaveText(text)
  }
}

/** Its hint says `text` on hover and on focus; Escape closes it. */
async function hinted(page: Page, control: Locator, text: string) {
  const hint = page.getByRole('tooltip').filter({ hasText: text })
  // From elsewhere: a control already reached opens nothing when reached again.
  await page.mouse.move(0, 0)
  await control.blur()
  for (const reach of [() => control.hover(), () => control.focus()]) {
    await reach()
    await expect(hint).toHaveCount(1)
    await page.keyboard.press('Escape')
    await expect(hint).toHaveCount(0)
  }
}

// A read a live update asked for may be under way when a test ends.
test.afterEach(({ page }) => page.unrouteAll({ behavior: 'wait' }))

for (const lang of Object.keys(LANGS) as (keyof typeof LANGS)[]) {
  const t = LANGS[lang]

  test(`the footer keeps its height and its buttons' places whatever it says (${lang})`, async ({ page, d }) => {
    const say = await counted(page, d, lang)
    // As the machine's fonts draw it, and with wider letters (WCAG 1.4.12), as another font would.
    const both = async () => {
      const plain = await drawn(page)
      const wide = await page.addStyleTag({ content: WIDE })
      const widened = await drawn(page)
      return { plain, widened, narrow: () => wide.evaluate(el => (el as Element).remove()) }
    }
    await say({}, null)
    const { narrow, ...quiet } = await both()
    await narrow()

    // The settings are an icon: named for a screen reader, and by the hint on focus and on hover.
    await hinted(page, page.getByRole('button', { name: t.settings, exact: true }), t.settings)

    for (const kind of Object.keys(KINDS) as (keyof typeof KINDS)[]) {
      for (const [i, n] of [1, 12].entries()) {
        const text = t[kind][i]!
        await say(KINDS[kind](n), text)
        // once: the boxes at one instant.
        const { narrow, ...said } = await both()
        expect(said, text).toEqual(quiet)
        // once: the boxes at one instant.
        expect(await words(page), text).toEqual(RULE)
        await narrow()
        // once: the boxes at one instant.
        expect(await words(page), text).toEqual(RULE)

        // Whole for a screen reader; on focus and on hover for everybody.
        const whole = `${t.machines} ${text}`
        await hinted(page, page.getByRole('button', { name: whole, exact: true }), whole)
      }
    }
  })

  test(`the footer's number is whole at the column's least width, picked, in wide letters (${lang})`, async ({ page, d }) => {
    await page.addInitScript(() => localStorage.setItem('workriver.next.left', '200'))
    const say = await counted(page, d, lang)
    await page.getByRole('button', { name: t.machines }).click()
    await expect(page.locator('[data-footer] [aria-current="page"]')).toHaveCount(1)
    await page.addStyleTag({ content: WIDE })
    await say({}, null)
    const quiet = await drawn(page)
    for (const kind of Object.keys(KINDS) as (keyof typeof KINDS)[]) {
      const text = t[kind][1]!.replace('12', '1234')
      await say(KINDS[kind](1234), text)
      // once: the boxes at one instant.
      expect(await words(page), text).toEqual(RULE)
      // once: as above.
      const { label: _, ...edges } = await drawn(page)
      expect(edges, text).toEqual({ height: quiet.height, machines: quiet.machines, settings: quiet.settings })
    }
  })

  test(`a press at the end of a long alarm, cleared before the release, opens the machines once (${lang})`, async ({ page, d }) => {
    await page.addInitScript(() => {
      const w = window as unknown as { opened: string[] }
      w.opened = []
      const push = history.pushState.bind(history)
      history.pushState = (data, unused, url) => {
        w.opened.push(String(url))
        push(data, unused, url)
      }
    })
    const say = await counted(page, d, lang)
    await say(KINDS.unconnected(12), t.unconnected[1]!)
    const end = (await page.locator('[data-trouble] > :last-child').boundingBox())!
    await page.mouse.move(end.x + end.width - 2, end.y + end.height / 2)
    await page.mouse.down()
    await say({}, null)
    await page.mouse.up()
    await expect(page.locator('[data-footer] [aria-current="page"]')).toHaveCount(1)
    // once: what the page recorded.
    expect(await page.evaluate(() => (window as unknown as { opened: string[] }).opened)).toEqual(['/machines'])
  })
}
