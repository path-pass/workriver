// A file of a line's change opened whole in the code view (page.md 5.2): src/big.ts, just under
// the 512 KiB the service reads whole (coloured as far as a file's steps reach), and src/mid.ts,
// whose two sides' steps a file's colouring holds (coloured whole; e2e/code.ts makes both). Each sample is a fresh reading ("read again"),
// the file shown alone, then "whole file" pressed: the service's answer (its time to the first
// byte and to the last, its size), the time from the press until every line of the file is a
// row and drawn, the time to draw its last line after a jump to its end, and in Chromium the
// longest task meanwhile. The machine's load is reported with each.
import { loadavg } from 'node:os'
import { expect, test } from '@playwright/test'
import { BIG, MID, codeLine, makeRepository } from '../e2e/code'
import { report, samples, stats, target } from './measure'

const FILES = [
  { path: 'src/big.ts', file: BIG, coloured: 'coloured in part' },
  { path: 'src/mid.ts', file: MID, coloured: 'coloured whole' },
]

for (const { path, file, coloured } of FILES)
  test(`a file opened whole: ${path}`, async ({ page, browserName }) => {
    const t = await target()
    try {
      const c = await codeLine(t.d, t.dir)
      makeRepository(c)
      await page.goto(t.d.code())
      await expect(page.locator('[data-level="one"]')).toBeVisible()
      await page.goto(`${new URL(page.url()).origin}/p/${c.project}/i/${c.intent}?view=code`)
      await expect(page.locator('[data-diff-file]').first()).toBeVisible()
      // Every line of the file, a removed and an added row for each changed one.
      const rows = file.lines + file.changed.length
      const served: { first_byte_ms: number; last_byte_ms: number; bytes: number }[] = []
      const drawn: { shown_ms: number; end_ms: number; longest_task_ms: number | null }[] = []
      const load = [loadavg()[0]!]
      await samples(5, async () => {
        await page.locator('[data-read-again]').click()
        await page.locator(`[data-file-row="${path}"] button`).first().click()
        await expect(page.locator(`[data-alone="${path}"] [data-whole="true"]`)).toBeVisible()
        const answer = page.waitForResponse(r => r.url().includes('/whole?'))
        const d = await page.evaluate(
          async ({ path, rows }) => {
            const frame = () => new Promise(r => requestAnimationFrame(r))
            const long: number[] = []
            const watch = PerformanceObserver.supportedEntryTypes?.includes('longtask') ? new PerformanceObserver(l => l.getEntries().forEach(e => long.push(e.duration))) : null
            watch?.observe({ type: 'longtask' })
            const alone = document.querySelector(`[data-alone="${CSS.escape(path)}"]`)!
            const t0 = performance.now()
            alone.querySelector<HTMLButtonElement>('[data-whole="true"]')!.click()
            while (Number(alone.querySelector('[data-diff-list]')?.getAttribute('data-rows')) !== rows || alone.querySelector('[data-gap]')) await frame()
            await frame()
            await frame()
            const shown = performance.now() - t0
            const scroller = alone.querySelector('[data-virtuoso-scroller]')!
            const t1 = performance.now()
            while (!alone.querySelector(`[data-index="${rows - 1}"]`)) {
              scroller.scrollTop = scroller.scrollHeight
              await frame()
            }
            await frame()
            const end = performance.now() - t1
            watch?.disconnect()
            return { shown_ms: shown, end_ms: end, longest_task_ms: watch ? Math.max(0, ...long) : null }
          },
          { path, rows },
        )
        const a = await answer
        const timing = a.request().timing()
        served.push({ first_byte_ms: timing.responseStart - timing.requestStart, last_byte_ms: timing.responseEnd - timing.requestStart, bytes: (await a.body()).length })
        drawn.push(d)
        load.push(loadavg()[0]!)
        return d.shown_ms
      })
      const counted = (xs: number[]) => stats(xs.slice(-5))
      report({
        item: `code view: a file opened whole (${path}, ${coloured})`,
        browser: browserName,
        data: t.data,
        rows,
        answer_bytes: served.at(-1)!.bytes,
        service_first_byte_ms: counted(served.map(s => s.first_byte_ms)),
        service_last_byte_ms: counted(served.map(s => s.last_byte_ms)),
        press_to_drawn_ms: counted(drawn.map(s => s.shown_ms)),
        jump_to_end_drawn_ms: counted(drawn.map(s => s.end_ms)),
        longest_task_ms: browserName === 'chromium' ? counted(drawn.map(s => s.longest_task_ms!)) : 'not observable in WebKit',
        load_1min: { first: load[0], last: load.at(-1), most: Math.max(...load) },
      })
    } finally {
      await t.stop()
    }
  })
