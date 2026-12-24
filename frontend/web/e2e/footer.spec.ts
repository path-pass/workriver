// The left column's footer (page.md 4) has one height and its two buttons one place, whatever it
// says: the words of a trouble take the room that is left and are cut there, whole one act away;
// their number shows at every width of the column.
// How much of them shows depends on the machine's fonts, so no width of theirs is asserted.
import type { Locator, Page } from '@playwright/test'
import type { ProjectList } from '../src/next/api/wire'
import { signIn } from './daemon'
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

/** The row's height, and the boxes of the label "machines" and of the settings from its left edge. */
const drawn = (page: Page) =>
  page.locator('[data-footer]').evaluate(row => {
    const at = row.getBoundingClientRect()
    const box = (el: Element) => {
      const b = el.getBoundingClientRect()
      return [b.left - at.left, b.right - at.left, b.top - at.top, b.bottom - at.top].map(Math.round)
    }
    return { height: Math.round(at.height), machines: box(row.querySelector('.picked-title')!), settings: box(row.lastElementChild!) }
  })

/** The words stay between the two, on one line, and end in "…" where they are cut, after their number. */
const words = (page: Page) =>
  page.locator('[data-trouble]').evaluate(el => {
    const [box, style] = [el.getBoundingClientRect(), getComputedStyle(el)]
    const [label, settings] = [el.previousElementSibling!.getBoundingClientRect(), el.closest('[data-footer]')!.lastElementChild!.getBoundingClientRect()]
    const number = document.createRange()
    number.setStart(el.firstChild!, 0)
    number.setEnd(el.firstChild!, /^\D*\d+/.exec(el.textContent)![0].length)
    // "…" is never wider than one em.
    const room = el.scrollWidth > el.clientWidth ? parseFloat(style.fontSize) : 0
    return {
      number: number.getBoundingClientRect().right + room <= box.right,
      between: box.left >= label.right && box.right <= settings.left,
      lines: Math.round(box.height / parseFloat(style.lineHeight)),
      cut: [style.overflow, style.textOverflow],
    }
  })

/** Its hint says `text` on hover and on focus; Escape closes it. */
async function hinted(page: Page, control: Locator, text: string) {
  const hint = page.getByRole('tooltip').filter({ hasText: text })
  for (const reach of [() => control.hover(), () => control.focus()]) {
    await reach()
    await expect(hint).toHaveCount(1)
    await page.keyboard.press('Escape')
    await expect(hint).toHaveCount(0)
  }
}

for (const lang of Object.keys(LANGS) as (keyof typeof LANGS)[]) {
  test(`the footer keeps its height and its buttons' places whatever it says (${lang})`, async ({ page, d }) => {
    const t = LANGS[lang]
    let now = none
    await page.route(u => u.pathname === '/api/projects', async r => {
      const answer = await r.fetch()
      await r.fulfill({ response: answer, json: { ...((await answer.json()) as ProjectList), ...now } })
    })
    await page.addInitScript(lang => localStorage.setItem('workriver.lang', lang), lang)
    await signIn(page, d)
    // As the machine's fonts draw it, and with wider letters (WCAG 1.4.12), as another font would.
    const both = async () => {
      const plain = await drawn(page)
      const wide = await page.addStyleTag({ content: '[data-footer] { letter-spacing: 0.12em }' })
      const widened = await drawn(page)
      return { plain, widened, narrow: () => wide.evaluate(el => (el as Element).remove()) }
    }
    const { narrow: _, ...quiet } = await both()

    // The settings are an icon: named for a screen reader, and by the hint on focus and on hover.
    const settings = page.getByRole('button', { name: t.settings, exact: true })
    await hinted(page, settings, t.settings)

    for (const kind of Object.keys(KINDS) as (keyof typeof KINDS)[]) {
      for (const [i, n] of [1, 12].entries()) {
        now = { ...none, ...KINDS[kind](n) }
        await page.reload()
        const text = t[kind][i]!
        await expect(page.locator('[data-trouble]')).toHaveText(text)
        const { narrow, ...said } = await both()
        expect(said, text).toEqual(quiet)
        const rule = { number: true, between: true, lines: 1, cut: ['hidden', 'ellipsis'] }
        expect(await words(page), text).toEqual(rule)
        await narrow()
        expect(await words(page), text).toEqual(rule)

        // Whole for a screen reader; on focus and on hover for everybody.
        const whole = `${t.machines} ${text}`
        await hinted(page, page.getByRole('button', { name: whole, exact: true }), whole)

        // At the column's least width, the number still.
        await page.locator('[data-footer]').evaluate(row => (row.style.width = '200px'))
        expect(await words(page), `${text}, 200 px`).toEqual(rule)
      }
    }
  })
}
