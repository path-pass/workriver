// What is dragged from another application and let go where the page takes nothing (page.md 3.5):
// the browser would load it in the page's place, with what the user was writing there.
import { writeFile } from 'node:fs/promises'
import type { CDPSession, Page } from '@playwright/test'
import { signIn } from './daemon'
import { expect, test } from './fixtures'

interface What { types: Record<string, string>; file?: string }

/**
 * Takes `what` over the middle of `at` and lets it go there: at once, or after a moment. In Chromium a
 * real drag, by the browser's own way for one that comes from outside. No other engine lets a test
 * do that, so there the page's word on each event is asked, and true is "the browser does nothing of
 * its own"; the desktop client's window cases drag for real in the system's WebKit.
 */
async function letGo(page: Page, cdp: CDPSession | null, at: string, what: What, quick: boolean) {
  const over = page.locator(at)
  if (cdp) {
    const box = (await over.boundingBox())!
    const data = { items: Object.entries(what.types).map(([mimeType, data]) => ({ mimeType, data })), files: what.file ? [what.file] : [], dragOperationsMask: 1 }
    for (const type of quick ? (['dragEnter', 'drop'] as const) : (['dragEnter', 'dragOver', 'dragOver', 'drop'] as const)) {
      await cdp.send('Input.dispatchDragEvent', { type, x: box.x + box.width / 2, y: box.y + box.height / 2, data })
    }
    return true
  }
  // once: the page's word, given while each event is.
  return over.evaluate((el, { types, file, quick }) => {
    const data = new DataTransfer()
    for (const [type, text] of Object.entries(types)) data.setData(type, text)
    if (file) data.items.add(new File(['x'], 'x.html', { type: 'text/html' }))
    const told = (type: string) => !el.dispatchEvent(new DragEvent(type, { bubbles: true, cancelable: true, dataTransfer: data }))
    return ['dragenter', ...(quick ? [] : ['dragover']), 'drop'].map(told).every(Boolean)
  }, { ...what, quick })
}

test('what is let go where nothing takes it leaves the page and its draft, signed in or not', async ({ page, d, browserName }, info) => {
  const file = info.outputPath('other.html')
  await writeFile(file, '<title>another document</title>')
  const link = `${d.origin}/machines`
  const drags: [string, What][] = [
    ['a link of the page\'s own', { types: { 'text/uri-list': link, 'text/plain': link } }],
    ['a link to elsewhere', { types: { 'text/uri-list': 'http://127.0.0.1:9/', 'text/plain': 'http://127.0.0.1:9/' } }],
    ['an address as text', { types: { 'text/plain': link } }],
    ['a file', { types: {}, file }],
  ]
  const cdp = browserName === 'chromium' ? await page.context().newCDPSession(page) : null
  const left: string[] = []
  page.on('request', r => r.isNavigationRequest() && left.push(r.url()))
  page.context().on('page', p => left.push(`a new page: ${p.url()}`))
  const stays = async (beside: string, draft: string) => {
    left.length = 0
    for (const [name, what] of drags) {
      for (const quick of [true, false]) {
        await page.locator(draft).fill('half written')
        const refused = await letGo(page, cdp, beside, what, quick)
        // Answered after whatever the drop began.
        await page.evaluate(() => fetch('/').then(r => r.text()))
        await expect(page.locator(draft), `${name}, ${quick ? 'at once' : 'after a moment'}`).toHaveValue('half written')
        // once: what the page said of the drag, and what the browser had begun by then.
        expect([name, quick, refused, left]).toEqual([name, quick, true, []])
      }
    }
  }
  await page.goto(`${d.origin}/sign-in`)
  await stays('main h1', 'input[autocomplete=username]')
  await page.locator('input[autocomplete=username]').fill('')
  await signIn(page, d)
  await page.locator('[data-project="harbor"]').click()
  await stays('[data-level="two"]', 'textarea >> nth=0')
})

test('a field keeps the text or the link let go on it, a form the files it takes, a row its own', async ({ page, d }) => {
  await page.goto(`${d.origin}/sign-in`)
  await expect(page.locator('input[autocomplete=username]')).toBeVisible()
  // Each event of a drag over each place: whether the browser is kept from its own way, and what is offered.
  const said = await page.evaluate(() => {
    document.body.insertAdjacentHTML('beforeend', `<p data-is="beside">a page</p><input data-is="field"><input data-is="field" type="password"><textarea data-is="field"></textarea>
      <input data-is="beside" readonly><textarea data-is="beside" disabled></textarea><input data-is="beside" type="checkbox">
      <form data-takes-files><p data-is="form">files here</p></form><ol><li data-is="row">a row</li></ol>`)
    const row = document.querySelector('[data-is="row"]')!
    for (const type of ['dragenter', 'dragover', 'drop']) row.addEventListener(type, e => e.preventDefault())
    const all: Record<string, string[]> = {}
    for (const what of ['text/uri-list', 'text/plain', 'Files']) for (const at of document.querySelectorAll<HTMLElement>('[data-is]')) for (const type of ['dragenter', 'dragover', 'drop']) {
      const e = new Event(type, { bubbles: true, cancelable: true })
      const data = { types: [what], dropEffect: 'copy' }
      Object.defineProperty(e, 'dataTransfer', { value: data })
      at.dispatchEvent(e)
      const got = (all[`${what} ${at.dataset.is}`] ??= [])
      const now = `${e.defaultPrevented ? 'kept' : 'the browser\'s'}, ${data.dropEffect}`
      if (!got.includes(now)) got.push(now)
    }
    return all
  })
  const texts = { beside: ['kept, none'], field: ['the browser\'s, copy'], form: ['kept, none'], row: ['kept, copy'] }
  const files = { beside: ['kept, none'], field: ['kept, none'], form: ['kept, copy'], row: ['kept, copy'] }
  const of = (what: string, places: object) => Object.entries(places).map(([at, x]) => [`${what} ${at}`, x])
  // once: the page's word on made-up events, all given by now.
  expect(said).toEqual(Object.fromEntries([...of('text/uri-list', texts), ...of('text/plain', texts), ...of('Files', files)]))
})
