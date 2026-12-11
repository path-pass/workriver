// The long channel (page.md 21.7, P2a): a jump lands on its message wherever it is in the
// conversation, and a tab hidden while more than three pages came catches up to the newest
// when shown again (rule 4: page after page, until a page has no `newer`).
import type { Page } from '@playwright/test'
import { project, signIn, type Daemon } from './daemon'
import { atFirstMeasured, expect, placeOf, positioned, settled, test } from './fixtures'

interface Message {
  id: string
}
interface ChatPage {
  messages: Message[]
  older?: string
}

/** Every message of a channel's main line, oldest first, read back page by page. */
async function whole(d: Daemon, place: string): Promise<Message[]> {
  const all: Message[] = []
  let before: string | undefined
  for (;;) {
    const q = new URLSearchParams({ place, limit: '200', ...(before ? { before } : {}) })
    const p = await d.api.get<ChatPage>(`/api/chat?${q}`)
    all.unshift(...p.messages)
    if (!p.older) return all
    before = p.older
  }
}

/** Shows or hides the tab, as the browser does when it goes to the background and back. */
async function visibility(page: Page, state: 'hidden' | 'visible') {
  await page.evaluate(s => {
    Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => s })
    Object.defineProperty(document, 'hidden', { configurable: true, get: () => s === 'hidden' })
    document.dispatchEvent(new Event('visibilitychange'))
  }, state)
}

const list = (page: Page) => page.locator('[data-conversation-list]')

/**
 * The reader turns the mouse wheel over the list, `dy` pixels a turn down (up when negative),
 * until `done`. A browser moves the view a limited way at each turn (WebKit on Linux some
 * 400 px however far the turn, of which the list gives back some 100 px as it measures the
 * rows the turn drew, and a turn can end where it began), so it takes as many turns as the way
 * is long: each turn is waited on until the page has its wheel event and the view has stood
 * still for ten frames, then `done` is asked. At the end of the list that way (its top, or its
 * bottom) `done` is waited for. The tests move the view by the reader's input wherever they
 * mean the reader: a move of the view that follows no input is the page's, and lets go of
 * nothing (page.md 3.4).
 */
async function wheelUntil(page: Page, dy: number, done: () => boolean | Promise<boolean>) {
  const scroller = list(page).locator('[data-virtuoso-scroller]')
  await scroller.hover()
  // The wheel events the page has had, counted from the first turn on.
  const had = () =>
    page.evaluate(() => {
      const w = window as unknown as { turns?: number }
      if (w.turns === undefined) {
        w.turns = 0
        window.addEventListener('wheel', () => w.turns!++, { capture: true, passive: true })
      }
      return w.turns
    })
  while (!(await done())) {
    const before = await had()
    await page.mouse.wheel(0, dy)
    const end = await scroller.evaluate(
      (e, { before, down }) =>
        new Promise<boolean>(ok => {
          let last = e.scrollTop
          let still = 0
          const frame = () => {
            if ((window as unknown as { turns: number }).turns <= before || e.scrollTop !== last) {
              still = 0
              last = e.scrollTop
            } else still++
            if (still >= 10) ok(down ? e.scrollHeight - e.clientHeight - e.scrollTop <= 1 : e.scrollTop <= 0)
            else requestAnimationFrame(frame)
          }
          requestAnimationFrame(frame)
        }),
      { before, down: dy > 0 },
    )
    if (end) break
  }
  await expect.poll(done).toBe(true)
}

const count = async (page: Page) => Number(await list(page).getAttribute('data-count'))

/** Signs in and waits for the page under its session, so that a new address keeps it. */
async function signedIn(page: Page, d: Daemon) {
  await signIn(page, d)
  await expect(page.locator('[data-level="one"]')).toBeVisible()
}

/**
 * A busy browser measures drawn rows late (WebKit under load: 300 ms after the scroll that drew
 * them). Once the tab's session storage has `late`, each observer of sizes is told of changes
 * 400 ms after the first of them (longer than the virtual list's own waits for sizes, 100 and
 * 150 ms): the list's and the page's alike. As a browser does, an observer is told once for
 * all the changes that came by then, the latest of each element's. The list reads the rows'
 * sizes when it is told, so a change told at once could measure a row drawn just before: none
 * is on its way when `late` is set (each was told at once before). A change is told where a
 * browser tells one: in a frame's step for observers of sizes, after its layout and its scroll
 * events (never between a turn of the wheel and the scroll it makes). When it is due, a hidden
 * box changes size, a frame is asked for, and the box's own observer, the first made, tells
 * it. `window.late` counts the notices told late.
 */
async function measuredLate(page: Page) {
  await page.addInitScript(() => {
    const Observer = window.ResizeObserver
    const due: (() => void)[] = []
    let box: HTMLElement | undefined
    let changes = 0
    const relay = new Observer(() => due.splice(0).forEach(tell => tell()))
    const inFrame = (tell: () => void) => {
      if (!box) {
        box = document.createElement('div')
        box.style.cssText = 'position:fixed;left:0;top:0;height:1px;width:1px;visibility:hidden;pointer-events:none'
        document.documentElement.append(box)
        relay.observe(box)
      }
      due.push(tell)
      // A width it has not had since the last frame: two changes due in one frame still change it.
      box.style.width = `${(++changes % 100) + 1}px`
      // And a frame, as a browser draws one where a size changes: WebKit draws none for a hidden
      // box's change alone, so the notice would wait for whatever else drew one.
      requestAnimationFrame(() => {})
    }
    window.ResizeObserver = class extends Observer {
      constructor(told: ResizeObserverCallback) {
        // The changes not told yet, the latest of each element's.
        let coming: Map<Element, ResizeObserverEntry> | undefined
        super((entries, o) => {
          if (sessionStorage.getItem('late') === null) return told(entries, o)
          if (coming) {
            for (const e of entries) coming.set(e.target, e)
            return
          }
          coming = new Map(entries.map(e => [e.target, e]))
          setTimeout(
            () =>
              inFrame(() => {
                const all = [...coming!.values()]
                coming = undefined
                const w = window as unknown as { late: number }
                w.late = (w.late ?? 0) + 1
                told(all, o)
              }),
            400,
          )
        })
      }
    }
  })
}

/** `small`'s long channel: harbor's first intent, ended, of some 430 messages (nine pages); its messages and its path. */
async function longChannel(d: Daemon) {
  const harbor = await project(d, 'harbor')
  const ended = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/projects/${harbor.id}/intents?state=ended`)
  const i1 = ended.items.find(i => i.no === 1)!
  const messages = await whole(d, `intent:${i1.id}`)
  expect(messages.length).toBeGreaterThan(400)
  return { harbor, messages, at: `/p/${harbor.id}/i/${i1.id}` }
}

/** A jump to `m`: drawn in view and marked as the one jumped to. */
async function jumpTo(page: Page, at: string, m: { id: string }) {
  await page.goto(`${new URL(page.url()).origin}${at}#m-${m.id}`)
  const row = page.locator(`[data-message="${m.id}"]`)
  await expect(row).toBeInViewport()
  await expect(row).toHaveAttribute('data-at', '')
  await expect(page.locator('[data-at]')).toHaveCount(1)
}

test('a_jump_lands_on_the_newest_message', async ({ page, d, browserName }) => {
  // In WebKit the newest, a card taller than the virtual list's estimate, is left short of the
  // view: it waits for the list drawn with real rows.
  test.fixme(browserName === 'webkit', 'waits for the list drawn with real rows')
  const { messages, at } = await longChannel(d)
  await signedIn(page, d)
  await jumpTo(page, at, messages[messages.length - 1]!)
})

test('a_jump_lands_on_the_message_wherever_it_is', async ({ page, d }) => {
  const { harbor, messages, at } = await longChannel(d)
  await signedIn(page, d)
  // The oldest and one in the middle (the newest: the test above).
  for (const m of [messages[0]!, messages[Math.floor(messages.length / 2)]!]) await jumpTo(page, at, m)
  // Paging up from a jump goes on above it, and the bottom of the list goes on below it.
  const middle = Math.floor(messages.length / 2)
  await page.goto(`${new URL(page.url()).origin}${at}#m-${messages[middle]!.id}`)
  await expect(page.locator(`[data-message="${messages[middle]!.id}"]`)).toBeInViewport()
  const held = Number(await list(page).getAttribute('data-count'))
  // The reader turns the wheel up to the top (on, as a user goes on scrolling) and an older
  // page comes above.
  await wheelUntil(page, -2000, async () => (await count(page)) > held)
  // And at its bottom, a newer page below it: this list does not reach the newest.
  await expect(list(page)).not.toHaveAttribute('data-end', '')
  const above = await count(page)
  await wheelUntil(page, 2000, async () => (await count(page)) > above)
  // A page read on is not a new message: the list, at its bottom, does not follow it down and
  // read on again by itself.
  await settled(page)
  await expect(list(page)).not.toHaveAttribute('data-end', '')
  // A message of another channel is not here.
  const other = (await whole(d, `project:${harbor.id}`))[0]!
  await page.goto(`${new URL(page.url()).origin}${at}#m-${other.id}`)
  await expect(page.locator('[data-not-here]').last()).toBeVisible()
})

test('a_jump_lands_on_its_message_when_a_page_comes_above_while_the_list_puts_itself_there', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  const ended = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/projects/${harbor.id}/intents?state=ended`)
  const i1 = ended.items.find(i => i.no === 1)!
  const messages = await whole(d, `intent:${i1.id}`)
  await signedIn(page, d)
  // The jump's page is cut to a few messages, so the list draws rows near its top at once and
  // asks for the page above. The test reads that page before it gives the jump's page, and the
  // page's read of it is answered by that copy once the list measures its first row: it comes
  // above while the list is putting itself at the message.
  const on = await atFirstMeasured(page, '[data-conversation-list]', { answer: 'before=' })
  let above: ChatPage | undefined
  await page.route(
    u => u.pathname === '/api/chat' && u.searchParams.has('around'),
    async r => {
      const u = new URL(r.request().url())
      u.searchParams.set('limit', '6')
      const res = await r.fetch({ url: u.toString() })
      const body = (await res.json()) as ChatPage
      above = await d.api.get<ChatPage>(`/api/chat?${new URLSearchParams({ place: u.searchParams.get('place')!, before: body.older! })}`)
      await on.give(above)
      return r.fulfill({ response: res, json: body })
    },
  )
  // A message in the middle of the channel: rows on both sides of it.
  const m = messages[Math.floor(messages.length / 2)]!
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${i1.id}#m-${m.id}`)
  // The read above had come when the list measured its first row, and its page is the list's top.
  expect((await on.measured).held).toBe(true)
  await expect(list(page)).toHaveAttribute('data-first', above!.messages[0]!.id)
  const at = `[data-message="${m.id}"]`
  await expect(page.locator(at)).toHaveAttribute('data-at', '')
  // Once every row has come and the list has put itself in place: the message whole in view.
  // Not centred: a page put above meanwhile can leave it off the middle (the list's known drift
  // when it corrects for rows measured above the view, left open for a unit of its own).
  await settled(page)
  await positioned(page, '[data-conversation-list]', at)
  const p = await placeOf(page, '[data-conversation-list]', at)
  expect(p.above).toBeGreaterThanOrEqual(-0.5)
  expect(p.below).toBeGreaterThanOrEqual(-0.5)
})

test('a_tab_hidden_over_three_pages_catches_up_to_the_newest', async ({ page, d }) => {
  test.setTimeout(180_000)
  const harbor = await project(d, 'harbor')
  await signedIn(page, d)
  // The project's channel, read from the newest.
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  const before = Number(await list(page).getAttribute('data-count'))
  await visibility(page, 'hidden')
  const reads: string[] = []
  page.on('request', r => r.url().includes('/api/chat?') && reads.push(r.url()))
  // 151 messages while hidden: a to-do started posts its card in the project's channel.
  const cards: string[] = []
  for (let k = 0; k < 151; k++) {
    const add = await d.api.post(`/api/projects/${harbor.id}/todos`, { title: `Made-up to-do ${k + 1}` })
    expect(add.status).toBe(200)
    const start = await d.api.post(`/api/todos/${add.body.todo.id}/start`)
    expect(start.status).toBe(200)
    cards.push(start.body.card)
  }
  await page.waitForTimeout(1500)
  expect(reads, 'a hidden tab reads nothing').toEqual([])
  await visibility(page, 'visible')
  // Shown again: every message it was not given, once each, and the newest drawn at the bottom.
  await expect(list(page)).toHaveAttribute('data-count', String(before + 151), { timeout: 30_000 })
  await expect(page.locator(`[data-message="${cards[cards.length - 1]}"]`)).toBeInViewport()
  const after = reads.filter(u => new URL(u).searchParams.has('after'))
  expect(after.length, 'page after page: three of 50, then the rest').toBeGreaterThanOrEqual(4)
  await settled(page)
  await expect(list(page)).toHaveAttribute('data-count', String(before + 151))
})

test('a_draft_has_no_conversation_until_it_is_delegated', async ({ page, d }) => {
  // An intent's channel is usable once it is delegated (chat.md 1): a draft's is not read.
  const harbor = await project(d, 'harbor')
  const draft = harbor.intents.find(i => i.state === 'draft' && i.machine === null)!
  const reads: string[] = []
  page.on('request', r => r.url().includes('/api/chat?') && reads.push(r.url()))
  await signedIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${draft.id}`)
  await expect(page.locator('[data-no-channel]')).toBeVisible()
  await settled(page)
  expect(reads.filter(u => u.includes(draft.id))).toEqual([])
  // A delegated intent's is.
  const delegated = harbor.intents.find(i => i.machine !== null)!
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${delegated.id}`)
  await expect(list(page)).toBeVisible()
  expect(reads.filter(u => u.includes(delegated.id)).length).toBeGreaterThan(0)
})

test('the_view_moves_only_by_the_reader_while_a_page_comes_above', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  const ended = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/projects/${harbor.id}/intents?state=ended`)
  const i1 = ended.items.find(i => i.no === 1)!
  await signedIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${i1.id}`)
  await expect(list(page)).toHaveAttribute('data-count', '50')
  await settled(page)
  // The older page is held until the reader is moving, so that it comes while the view moves.
  let release!: () => void
  const held = new Promise<void>(ok => (release = ok))
  await page.route('**/api/chat?*before=*', async r => {
    await held
    await r.continue()
  })
  const asked = page.waitForRequest(r => r.url().includes('/api/chat?') && r.url().includes('before='))
  const scroller = list(page).locator('[data-virtuoso-scroller]')
  // The reader holds the pointer on the list, as on its bar to drag it: from here on the view
  // moves with no other input event (each move below is the bar's).
  await scroller.hover()
  await page.mouse.down()
  // The rows the reader will pass are drawn once first (the top, which asks for the older page,
  // then back down), so that what moves the view below is only the page that comes.
  await scroller.evaluate(async s => {
    const frames = async (n: number) => {
      for (let k = 0; k < n; k++) await new Promise(ok => requestAnimationFrame(ok))
    }
    for (let y = s.scrollTop; y > 0; y -= 300) {
      s.scrollTop = y
      await frames(2)
    }
    s.scrollTop = 0
    await frames(10)
    s.scrollTop = 600
    await frames(30)
  })
  await asked
  // The reader drags the view by its bar, the pointer still held. Up,
  // 24 px a frame for a second, on into the page that comes meanwhile, then still for a second.
  // After each move the row at the top of the view is where the move put it; on the next frame
  // it is still there: nothing but the reader moved the view, not the page put above, not its
  // rows drawn.
  const moving = scroller.evaluate(async s => {
    const list = s.closest<HTMLElement>('[data-conversation-list]')!
    const held = Number(list.dataset.count)
    const frame = () => new Promise(ok => requestAnimationFrame(ok))
    const box = () => s.getBoundingClientRect().top
    const top = () => {
      const row = [...s.querySelectorAll<HTMLElement>('[data-message]')].find(x => x.getBoundingClientRect().bottom > box())!
      return { id: row.dataset.message!, at: row.getBoundingClientRect().top - box() }
    }
    const off = (k: { id: string; at: number }) => {
      const row = s.querySelector<HTMLElement>(`[data-message="${k.id}"]`)
      return row ? Math.abs(row.getBoundingClientRect().top - box() - k.at) : Infinity
    }
    let worst = 0
    for (let f = 0; f < 120; f++) {
      if (f < 60) s.scrollTop -= 24
      const kept = top()
      await frame()
      worst = Math.max(worst, off(kept))
    }
    return { added: Number(list.dataset.count) - held, worst }
  })
  await page.waitForTimeout(200)
  release()
  const r = await moving
  await page.mouse.up()
  expect(r.added, 'the older page came while the view moved').toBe(50)
  expect(r.worst, 'the most a row moved in a frame by anything but the reader').toBeLessThanOrEqual(1)
})

test('a_page_put_above_is_drawn_hidden_and_measured_once', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  const ended = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/projects/${harbor.id}/intents?state=ended`)
  const i1 = ended.items.find(i => i.no === 1)!
  await signedIn(page, d)
  // Every measurement of a row drawn hidden (a message outside the list's own rows), counted.
  await page.addInitScript(() => {
    const w = window as unknown as { hidden: number }
    w.hidden = 0
    const own = Element.prototype.getBoundingClientRect
    Element.prototype.getBoundingClientRect = function (this: Element) {
      if (this.hasAttribute('data-message') && this.closest('[aria-hidden="true"]') && !this.closest('[data-index]')) w.hidden++
      return own.call(this)
    }
  })
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${i1.id}`)
  await expect(list(page)).toHaveAttribute('data-count', '50')
  await settled(page)
  expect(await page.evaluate(() => (window as unknown as { hidden: number }).hidden)).toBe(0)
  // The reader turns the wheel up until the older page is put above.
  await wheelUntil(page, -2000, async () => (await count(page)) > 50)
  await expect(list(page)).toHaveAttribute('data-count', '100')
  await page.evaluate(async () => {
    for (let f = 0; f < 10; f++) await new Promise(ok => requestAnimationFrame(ok))
  })
  // Its 50 rows, each once: not again while its heights are given before it is put above.
  expect(await page.evaluate(() => (window as unknown as { hidden: number }).hidden)).toBe(50)
})

test('a_row_put_above_at_a_fractional_width_has_the_height_it_is_drawn_at', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  const ended = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/projects/${harbor.id}/intents?state=ended`)
  const i1 = ended.items.find(i => i.no === 1)!
  await signedIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${i1.id}`)
  await expect(list(page)).toHaveAttribute('data-count', '50')
  await settled(page)
  // The older page is read and held, to choose the width before it is put above.
  let release!: () => void
  const held = new Promise<void>(ok => (release = ok))
  type Row = { id: string; text: string; author: { kind: string } }
  let older!: (m: Row[]) => void
  const read = new Promise<Row[]>(ok => (older = ok))
  let asked = false
  await page.route('**/api/chat?*before=*', async r => {
    asked = true
    const res = await r.fetch()
    const body = await res.json()
    older(body.messages)
    await held
    await r.fulfill({ response: res, json: body })
  })
  const scroller = list(page).locator('[data-virtuoso-scroller]')
  // The reader turns the wheel up until the older page is asked for.
  await wheelUntil(page, -2000, () => asked)
  // Nearest the view first; those drawn as their one paragraph (a sentence, not a system line's
  // smaller text nor a note in Markdown's lines), as the model row below is.
  const coming = (await read).filter(m => m.author.kind !== 'system' && !m.text.includes('\n')).reverse()
  // A width with a fraction at which one of the rows coming breaks a line otherwise than at that
  // width rounded (as a box given a copied clientWidth would), the list set to it, and that
  // row's sizes watched.
  const chosen = await scroller.evaluate((s, coming) => {
    const rows = s.querySelector<HTMLElement>('[data-testid="virtuoso-item-list"]')!
    const outer = s.closest<HTMLElement>('[data-conversation-list]')!
    const probe = document.createElement('div')
    probe.style.cssText = 'position:absolute;visibility:hidden;left:0;top:0'
    outer.append(probe)
    // A row drawn as one paragraph: which rows are drawn first depends on how far the wheel went.
    const like = [...s.querySelectorAll<HTMLElement>('[data-message]')].find(r => r.dataset.author !== 'system' && r.querySelector('[data-text] p:only-child'))
    if (!like) throw new Error('no row drawn as one paragraph to measure the rows coming by')
    const model = like.cloneNode(true) as HTMLElement
    probe.append(model)
    const high = (text: string, w: number) => {
      probe.style.width = `${w}px`
      model.querySelector('p')!.textContent = text
      return model.getBoundingClientRect().height
    }
    const full = rows.getBoundingClientRect().width
    let found: { id: string; w: number } | undefined
    for (let x = Math.floor(full) - 1; x > full - 120 && !found; x--) {
      for (const m of coming) {
        const f = [0.25, 0.75].find(f => high(m.text, x + f) !== high(m.text, Math.round(x + f)))
        if (f !== undefined) {
          found = { id: m.id, w: x + f }
          break
        }
      }
    }
    probe.remove()
    if (!found) return undefined
    // Out of the flex layout to keep that width, at the height it had.
    outer.style.height = `${outer.getBoundingClientRect().height}px`
    outer.style.width = `${outer.getBoundingClientRect().width - (full - found.w)}px`
    outer.style.flex = 'none'
    const sizes: number[] = []
    new MutationObserver(() => {
      const row = s.querySelector<HTMLElement>(`[data-index] [data-message="${found.id}"]`)?.closest<HTMLElement>('[data-known-size]')
      if (row && sizes[sizes.length - 1] !== Number(row.dataset.knownSize)) sizes.push(Number(row.dataset.knownSize))
    }).observe(s, { subtree: true, childList: true, attributes: true, attributeFilter: ['data-known-size'] })
    ;(window as unknown as { sizes: number[] }).sizes = sizes
    return { ...found, width: rows.getBoundingClientRect().width }
  }, coming)
  expect(chosen, 'a width at a line break of a row coming').toBeDefined()
  expect(chosen!.width).toBeCloseTo(chosen!.w, 2)
  release()
  await expect(list(page)).toHaveAttribute('data-count', '100')
  // The reader turns the wheel up until the row is drawn, and the page draws a while after.
  const row = page.locator(`[data-index] [data-message="${chosen!.id}"]`)
  await scroller.hover()
  for (let f = 0; f < 400 && (await row.count()) === 0; f++) await page.mouse.wheel(0, -20)
  await page.evaluate(async () => {
    for (let f = 0; f < 10; f++) await new Promise(ok => requestAnimationFrame(ok))
  })
  const real = await row.evaluate(r => Math.round(r.closest('[data-known-size]')!.getBoundingClientRect().height))
  // The size the list had for it before it was drawn is the size it is drawn at: never corrected.
  expect(await page.evaluate(() => (window as unknown as { sizes: number[] }).sizes)).toEqual([real])
})

test('a_list_the_reader_brought_back_to_its_bottom_follows_a_new_message', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  expect((await whole(d, `project:${harbor.id}`)).length, 'more than a page: one comes above').toBeGreaterThan(50)
  // The new message's to-do, made beforehand: its start posts its card in the project's channel.
  const add = await d.api.post(`/api/projects/${harbor.id}/todos`, { title: 'Made-up to-do at the bottom' })
  await signedIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  const held = Number(await list(page).getAttribute('data-count'))
  const scroller = list(page).locator('[data-virtuoso-scroller]')
  // The reader turns the wheel up until the older page is asked for: it comes above (a while
  // after, the reader still by then), and the reader turns it straight back down to the bottom
  // as soon as it is drawn; the new message comes right after.
  let asked = false
  await page.route('**/api/chat?*before=*', async r => {
    asked = true
    await new Promise(ok => setTimeout(ok, 400))
    await r.continue()
  })
  await wheelUntil(page, -2000, () => asked)
  await expect(list(page)).not.toHaveAttribute('data-count', String(held))
  await wheelUntil(page, 2000, () => scroller.evaluate(e => e.scrollHeight - e.clientHeight - e.scrollTop <= 1))
  const start = await d.api.post(`/api/todos/${add.body.todo.id}/start`)
  expect(start.status).toBe(200)
  // It is drawn at the bottom, in view, and the list stays at its bottom.
  await expect(page.locator(`[data-message="${start.body.card}"]`)).toBeInViewport({ ratio: 1 })
  await expect.poll(() => scroller.evaluate(e => e.scrollHeight - e.clientHeight - e.scrollTop)).toBeLessThanOrEqual(2)
})

// Open defect: waits for one writer of the list's place (lib/place.ts writes the real bottom, the list scrolls by its estimates).
test.fixme('a_list_opened_at_its_bottom_is_never_short_of_it_once_it_has_been_there', async ({ page, d }) => {
  // Each frame from the page's start, once the list's rows are taller than its view: how far the
  // view is from the list's bottom. Nobody moves it: no reader input in this test.
  await page.addInitScript(() => {
    const w = window as unknown as { gaps: [number, boolean][] }
    w.gaps = []
    const frame = () => {
      const s = document.querySelector<HTMLElement>('[data-conversation-list] [data-virtuoso-scroller]')
      const rows = s?.querySelector<HTMLElement>('[data-testid="virtuoso-item-list"]')
      if (s && rows && s.scrollHeight > s.clientHeight + 1) w.gaps.push([s.scrollHeight - s.clientHeight - s.scrollTop, getComputedStyle(rows).visibility !== 'hidden'])
      requestAnimationFrame(frame)
    }
    requestAnimationFrame(frame)
  })
  const harbor = await project(d, 'harbor')
  await signedIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  // Rows measured taller than estimated while it puts itself there move nothing it shows: once
  // the view has been at the bottom, it is at the bottom in every frame after.
  const gaps = await page.evaluate(() => (window as unknown as { gaps: [number, boolean][] }).gaps)
  const there = gaps.findIndex(([g]) => g <= 1)
  expect(there, 'the view came to the bottom').toBeGreaterThanOrEqual(0)
  const short = gaps.slice(there).filter(([g]) => g > 2)
  expect({ shown: short.filter(([, v]) => v).map(([g]) => g), hidden: short.filter(([, v]) => !v).map(([g]) => g) }, 'frames short of the bottom after it').toEqual({ shown: [], hidden: [] })
})

test('a_list_at_its_bottom_follows_a_new_message_measured_late', async ({ page, d }) => {
  await measuredLate(page)
  const harbor = await project(d, 'harbor')
  const add = await d.api.post(`/api/projects/${harbor.id}/todos`, { title: 'Made-up to-do at the bottom' })
  await signedIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  const scroller = list(page).locator('[data-virtuoso-scroller]')
  const bottom = () => scroller.evaluate(e => e.scrollHeight - e.clientHeight - e.scrollTop)
  expect(await bottom()).toBeLessThanOrEqual(2)
  await page.evaluate(() => sessionStorage.setItem('late', ''))
  // A new message comes: drawn whole at the bottom, and the list stays at its bottom.
  const start = await d.api.post(`/api/todos/${add.body.todo.id}/start`)
  expect(start.status).toBe(200)
  await expect(page.locator(`[data-message="${start.body.card}"]`)).toBeInViewport({ ratio: 1 })
  await expect.poll(bottom).toBeLessThanOrEqual(2)
})

test('a_jump_measured_late_draws_its_message_first_and_lands_on_it', async ({ page, d }) => {
  await measuredLate(page)
  // The places in the list of its first drawing's rows (the list's indexes: a row it draws only
  // to measure one holds its first message at the place it is going to).
  await page.addInitScript(() => {
    new MutationObserver((_, o) => {
      const rows = [...document.querySelectorAll<HTMLElement>('[data-conversation-list] [data-index]')]
      if (rows.length === 0) return
      ;(window as unknown as { first: string[] }).first = rows.map(r => r.dataset.index!)
      o.disconnect()
    }).observe(document, { subtree: true, childList: true })
  })
  const harbor = await project(d, 'harbor')
  const ended = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/projects/${harbor.id}/intents?state=ended`)
  const i1 = ended.items.find(i => i.no === 1)!
  const messages = await whole(d, `intent:${i1.id}`)
  await signedIn(page, d)
  await page.evaluate(() => sessionStorage.setItem('late', ''))
  const older: string[] = []
  page.on('request', r => {
    const u = new URL(r.url())
    if (u.pathname === '/api/chat' && u.searchParams.get('place') === `intent:${i1.id}` && u.searchParams.has('before')) older.push(r.url())
  })
  const m = messages[Math.floor(messages.length / 2)]!
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${i1.id}#m-${m.id}`)
  const row = page.locator(`[data-message="${m.id}"]`)
  await expect(row).toHaveAttribute('data-at', '')
  // The list is first drawn at the message's place, not at its top: so no page above is asked
  // for, and the message's place in the list does not change under the jump.
  const place = await page.locator('[data-conversation-list] [data-index]', { has: row }).getAttribute('data-index')
  expect(await page.evaluate(() => (window as unknown as { first: string[] }).first)).toContain(place)
  // Once every late size has come, the message is still in view, and nothing was read above it.
  await settled(page)
  await expect(row).toBeInViewport()
  expect(older).toEqual([])
})

test('a_reader_scrolling_up_by_the_wheel_is_let_go_at_once_while_rows_are_measured_late', async ({ page, d }) => {
  await measuredLate(page)
  const harbor = await project(d, 'harbor')
  const add = await d.api.post(`/api/projects/${harbor.id}/todos`, { title: 'Made-up to-do at the bottom' })
  await signedIn(page, d)
  // The project's channel, opened at the newest: the list holds its bottom.
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  const scroller = list(page).locator('[data-virtuoso-scroller]')
  const gap = () => scroller.evaluate(e => e.scrollHeight - e.clientHeight - e.scrollTop)
  expect(await gap()).toBeLessThanOrEqual(2)
  await page.evaluate(() => sessionStorage.setItem('late', ''))
  // From now on, each frame's distance of the view from the list's bottom, and whether the
  // reader had turned the wheel by then.
  await scroller.evaluate(s => {
    const w = window as unknown as { gaps: [number, boolean][]; turned: boolean }
    w.gaps = []
    w.turned = false
    window.addEventListener('wheel', () => (w.turned = true), { capture: true, passive: true })
    const frame = () => {
      w.gaps.push([s.scrollHeight - s.clientHeight - s.scrollTop, w.turned])
      requestAnimationFrame(frame)
    }
    requestAnimationFrame(frame)
  })
  // A new message comes and is drawn, its size not yet told; the reader turns the wheel up at
  // once, past the rows drawn, into rows the list has not measured.
  const start = await d.api.post(`/api/todos/${add.body.todo.id}/start`)
  expect(start.status).toBe(200)
  await expect(page.locator(`[data-message="${start.body.card}"]`)).toBeAttached()
  await scroller.hover()
  await page.mouse.wheel(0, -1200)
  // The sizes come late, one change after another; from the turn on, until every change has
  // been told and a while after, the list is never put back to its bottom: its place is let go.
  let told = -1
  await expect
    .poll(
      async () => {
        const was = told
        told = await page.evaluate(() => (window as unknown as { late?: number }).late ?? 0)
        return told > 0 && told === was
      },
      { intervals: [1000], timeout: 30_000 },
    )
    .toBe(true)
  const gaps = await page.evaluate(() => (window as unknown as { gaps: [number, boolean][] }).gaps)
  const turn = gaps.findIndex(([, turned]) => turned)
  expect(turn, 'frames before the turn and after it').toBeGreaterThan(0)
  const after = gaps.slice(turn).map(([g]) => g)
  expect(Math.max(...after), 'the turn moved the view up').toBeGreaterThan(gaps[turn - 1]![0])
  expect(Math.min(...after), 'the nearest the view came back to its bottom').toBeGreaterThan(1)
})

test('a_reader_paging_up_by_a_key_is_let_go_and_a_new_message_does_not_move_the_view', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  const add = await d.api.post(`/api/projects/${harbor.id}/todos`, { title: 'Made-up to-do at the bottom' })
  await signedIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  const scroller = list(page).locator('[data-virtuoso-scroller]')
  const gap = () => scroller.evaluate(e => e.scrollHeight - e.clientHeight - e.scrollTop)
  expect(await gap()).toBeLessThanOrEqual(2)
  // The list has the focus and the reader pages up by the key.
  await scroller.focus()
  await page.keyboard.press('PageUp')
  await expect.poll(gap).toBeGreaterThan(100)
  await settled(page)
  // The row at the top of the view, and where it is.
  const kept = await scroller.evaluate(s => {
    const box = s.getBoundingClientRect().top
    const row = [...s.querySelectorAll<HTMLElement>('[data-message]')].find(x => x.getBoundingClientRect().bottom > box)!
    return { id: row.dataset.message!, at: row.getBoundingClientRect().top - box }
  })
  // A new message comes below: the view stays where the reader put it.
  const start = await d.api.post(`/api/todos/${add.body.todo.id}/start`)
  expect(start.status).toBe(200)
  await expect(list(page)).toHaveAttribute('data-last', start.body.card)
  await settled(page)
  await expect(page.locator(`[data-message="${start.body.card}"]`)).not.toBeInViewport()
  const now = await scroller.evaluate((s, id) => s.querySelector(`[data-message="${id}"]`)!.getBoundingClientRect().top - s.getBoundingClientRect().top, kept.id)
  expect(Math.abs(now - kept.at), 'how far the row at the top moved').toBeLessThanOrEqual(1)
})

test('an_intent_whose_read_waits_shows_the_list_placeholder', async ({ page, d }) => {
  // page.md 11: a list being read shows its placeholder, also while the intent's own read waits.
  const harbor = await project(d, 'harbor')
  const delegated = harbor.intents.find(i => i.machine !== null)!
  await signedIn(page, d)
  let release!: () => void
  const held = new Promise<void>(ok => (release = ok))
  await page.route(`**/api/intents/${delegated.id}`, async r => {
    await held
    await r.continue()
  })
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${delegated.id}`)
  const right = page.locator('[data-conversation-title] ~ [data-placeholder]')
  await expect(right).toBeVisible()
  release()
  await expect(list(page)).toBeVisible()
  await expect(right).toHaveCount(0)
})
