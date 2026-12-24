// The left column's footer (page.md 4) has one height and its two labels one place, whatever it
// says: the words of a trouble take the room that is left and are cut there, whole one act away.
// How much of them shows depends on the machine's fonts, so no width of theirs is asserted.
import type { Page } from '@playwright/test'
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

/** The row's height, and the boxes of its two labels from its own left edge. */
const drawn = (page: Page, labels: { machines: string; settings: string }) =>
  page.locator('[data-footer]').evaluate((row, labels) => {
    const at = row.getBoundingClientRect()
    const walk = document.createTreeWalker(row, NodeFilter.SHOW_TEXT)
    const boxes: Record<string, number[]> = {}
    for (let n = walk.nextNode(); n; n = walk.nextNode()) {
      const name = Object.entries(labels).find(([, text]) => text === n.textContent)?.[0]
      if (!name) continue
      const range = document.createRange()
      range.selectNodeContents(n)
      const b = range.getBoundingClientRect()
      boxes[name] = [b.left - at.left, b.right - at.left, b.top - at.top, b.bottom - at.top].map(Math.round)
    }
    return { height: Math.round(at.height), ...boxes }
  }, labels)

/** The words stay between the two labels, on one line, and end in "…" where they are cut. */
const words = (page: Page) =>
  page.locator('[data-trouble]').evaluate(el => {
    const [box, style] = [el.getBoundingClientRect(), getComputedStyle(el)]
    const [label, settings] = [el.previousElementSibling!.getBoundingClientRect(), el.closest('[data-footer]')!.lastElementChild!.getBoundingClientRect()]
    return {
      between: box.left >= label.right && box.right <= settings.left,
      lines: Math.round(box.height / parseFloat(style.lineHeight)),
      cut: [style.overflow, style.textOverflow],
    }
  })

for (const lang of Object.keys(LANGS) as (keyof typeof LANGS)[]) {
  test(`the footer keeps its height and its labels' places whatever it says (${lang})`, async ({ page, d }) => {
    const t = LANGS[lang]
    const labels = { machines: t.machines, settings: t.settings }
    let now = none
    await page.route(u => u.pathname === '/api/projects', async r => {
      const answer = await r.fetch()
      await r.fulfill({ response: answer, json: { ...((await answer.json()) as ProjectList), ...now } })
    })
    await page.addInitScript(lang => localStorage.setItem('workriver.lang', lang), lang)
    await signIn(page, d)
    // As the machine's fonts draw it, and with wider letters (WCAG 1.4.12), as another font would.
    const both = async () => {
      const plain = await drawn(page, labels)
      const wide = await page.addStyleTag({ content: '[data-footer] { letter-spacing: 0.12em }' })
      const widened = await drawn(page, labels)
      return { plain, widened, narrow: () => wide.evaluate(el => (el as Element).remove()) }
    }
    const { narrow: _, ...quiet } = await both()
    expect(Object.keys(quiet.plain)).toEqual(['height', 'machines', 'settings'])

    for (const kind of Object.keys(KINDS) as (keyof typeof KINDS)[]) {
      for (const [i, n] of [1, 12].entries()) {
        now = { ...none, ...KINDS[kind](n) }
        await page.reload()
        const text = t[kind][i]!
        await expect(page.locator('[data-trouble]')).toHaveText(text)
        const { narrow, ...said } = await both()
        expect(said, text).toEqual(quiet)
        const rule = { between: true, lines: 1, cut: ['hidden', 'ellipsis'] }
        expect(await words(page), text).toEqual(rule)
        await narrow()
        expect(await words(page), text).toEqual(rule)

        // Whole for a screen reader; on focus and on hover for everybody.
        const button = page.getByRole('button', { name: `${labels.machines} ${text}`, exact: true })
        const whole = page.getByRole('tooltip').filter({ hasText: `${labels.machines} ${text}` })
        await button.focus()
        await expect(whole).toHaveCount(1)
        await page.keyboard.press('Escape')
        await expect(whole).toHaveCount(0)
        await button.blur()
        await button.hover()
        await expect(whole).toHaveCount(1)
      }
    }
  })
}
