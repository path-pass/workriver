// How the page's tests judge "nothing the user can press changes its place unless the user acts"
// (page.md 10): the boxes of the controls inside a region before a change and after it, by the
// element itself, and where the page, that region and what is inside it are scrolled to. Boxes and not the
// browser's layout-shift entries, which only Chromium has.
import type { JSHandle, Locator, Page } from '@playwright/test'

/** What can be pressed. */
const CONTROLS = 'button, a[href], input, select, textarea, [role="button"], [role="tab"], [tabindex]:not([tabindex="-1"])'

interface Seen {
  controls: { e: Element; name: string; x: number; y: number; w: number; h: number }[]
  scrolls: { e: Element; name: string; top: number; left: number }[]
}

/** The controls of `region` as they are drawn now, and where it, what holds it and what is in it are scrolled to. */
export async function places(region: Locator): Promise<JSHandle<Seen>> {
  return region.evaluateHandle(look, CONTROLS)
}

/** Runs in the page. */
function look(region: Element, controls: string): Seen {
  const name = (e: Element) => `${e.closest('[data-agent],[data-machine-card]')?.querySelector('[data-pick]')?.textContent ?? ''} ${e.getAttribute('data-act') ?? e.getAttribute('aria-label') ?? e.textContent ?? e.tagName}`.trim().slice(0, 80)
  return {
    controls: [...region.querySelectorAll(controls)]
      .filter(e => e.checkVisibility({ visibilityProperty: true }))
      .map(e => {
        const r = e.getBoundingClientRect()
        return { e, name: name(e), x: r.x, y: r.y, w: r.width, h: r.height }
      })
      .filter(c => c.w > 0 && c.h > 0),
    scrolls: [document.scrollingElement!, ...document.querySelectorAll('*')].filter(e => (e.contains(region) || region.contains(e)) && ( e.scrollHeight > e.clientHeight || e.scrollWidth > e.clientWidth)).map(e => ({ e, name: e.getAttribute('aria-label') ?? e.tagName, top: e.scrollTop, left: e.scrollLeft })),
  }
}

/**
 * What the rule finds wrong between `before` and now: a control in both whose box is another by
 * more than half a pixel, a control that stands where another stood, a region scrolled. A control
 * may go, its place left empty, and come where none was.
 */
export async function moved(region: Locator, before: JSHandle<Seen>): Promise<string[]> {
  const now = await region.evaluateHandle(look, CONTROLS)
  return region.page().evaluate(
    ([before, now]) => {
      const wrong: string[] = []
      const box = (c: { x: number; y: number; w: number; h: number }) => [c.x, c.y, c.w, c.h].map(n => Math.round(n * 10) / 10).join(' ')
      const over = (a: Seen['controls'][number], b: Seen['controls'][number]) => a.x < b.x + b.w - 0.5 && b.x < a.x + a.w - 0.5 && a.y < b.y + b.h - 0.5 && b.y < a.y + a.h - 0.5
      const was = new Map(before.controls.map(c => [c.e, c]))
      for (const c of now.controls) {
        const b = was.get(c.e)
        if (b) {
          if ([c.x - b.x, c.y - b.y, c.w - b.w, c.h - b.h].some(d => Math.abs(d) > 0.5)) wrong.push(`"${c.name}" moved from ${box(b)} to ${box(c)}`)
        } else {
          const stood = before.controls.find(b => !b.e.contains(c.e) && !c.e.contains(b.e) && over(b, c))
          if (stood) wrong.push(`"${c.name}" stands where "${stood.name}" stood`)
        }
      }
      for (const s of before.scrolls) if (s.e.isConnected && (Math.abs(s.e.scrollTop - s.top) > 0.5 || Math.abs(s.e.scrollLeft - s.left) > 0.5)) wrong.push(`"${s.name}" was scrolled from ${s.top} to ${s.e.scrollTop}`)
      return wrong
    },
    [before, now] as const,
  )
}

/** Moves the mouse to the middle of `target` as it is drawn now, and gives that point. */
export async function aim(page: Page, target: Locator) {
  const b = (await target.boundingBox())!
  const at = { x: b.x + b.width / 2, y: b.y + b.height / 2 }
  await page.mouse.move(at.x, at.y)
  return at
}
