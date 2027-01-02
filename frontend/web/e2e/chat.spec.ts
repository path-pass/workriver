// The long channel (page.md 21.7, P2a): a jump lands on its message wherever it is in the
// conversation, and a tab hidden while more than three pages came catches up to the newest
// when shown again (rule 4: page after page, until a page has no `newer`).
import type { Locator, Page, Request } from '@playwright/test'
import { project, signIn, type Daemon } from './daemon'
import { atFirstMeasured, expect, fixedTest, managersRestarted, rewrite, settled, test, visibility } from './fixtures'

interface Message {
  id: string
  author: { kind: string }
  kind: string
  recipient: string | null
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

const list = (page: Page) => page.locator('[data-conversation-list]')

// The wheel events the page has had, counted from the first turn on.
const wheelTurns = (page: Page) =>
  page.evaluate(() => {
    const w = window as unknown as { turns?: number }
    if (w.turns === undefined) {
      w.turns = 0
      window.addEventListener('wheel', () => w.turns!++, { capture: true, passive: true })
    }
    return w.turns
  })

/**
 * The reader turns the mouse wheel over the list, `dy` pixels a turn down (up when negative),
 * until `done`. A browser moves the view a limited way at each turn (WebKit on Linux some
 * 400 px however far the turn, of which the list gives back some 100 px as it measures the
 * rows the turn drew, and a turn can end where it began), so it takes as many turns as the way
 * is long: each turn is waited on until the page has its wheel event and the view has stood
 * still for ten frames, then `done` is asked. At the edge of a window the next turn is driven
 * by the next page drawn, up to `oldest` or down to the newest. A turn up without `oldest`
 * goes only as far as the first request (the test may hold its answer).
 * The tests move the view by the reader's input wherever they
 * mean the reader: a move of the view that follows no input is the page's, and lets go of
 * nothing (page.md 3.4).
 */
async function wheelUntil(page: Page, dy: number, done: () => boolean | Promise<boolean>, oldest?: string) {
  const scroller = list(page).locator('[data-scroller]')
  const edge = dy > 0 ? 'data-last' : 'data-first'
  await scroller.hover()
  while (!(await done())) {
    const before = await wheelTurns(page)
    await page.mouse.wheel(0, dy)
    const at = await scroller.evaluate(
      (e, { before, edge }) =>
        new Promise<string | null>(ok => {
          let last = e.scrollTop
          let still = 0
          const frame = () => {
            if ((window as unknown as { turns: number }).turns <= before || e.scrollTop !== last) {
              still = 0
              last = e.scrollTop
            } else still++
            if (still < 10) return requestAnimationFrame(frame)
            const end = edge === 'data-last' ? e.scrollHeight - e.clientHeight - e.scrollTop <= 1 : e.scrollTop <= 0
            ok(end ? e.closest('[data-conversation-list]')!.getAttribute(edge) : null)
          }
          requestAnimationFrame(frame)
        }),
      { before, edge },
    )
    if (at === null) continue
    if ((dy < 0 && (!oldest || at === oldest)) || (await done())) break
    // The page may already have arrived between measuring the edge and testing the target.
    const moved = await list(page).evaluate((el, { edge, at }) => {
      const changed = () => el.getAttribute(edge) !== at
      const newest = () => edge === 'data-last' && el.hasAttribute('data-end')
      return new Promise<boolean>(ok => {
        const check = () => {
          if (!changed() && !newest()) return
          observer.disconnect()
          ok(changed())
        }
        const observer = new MutationObserver(check)
        observer.observe(el, { attributeFilter: [edge, 'data-end'] })
        check()
      })
    }, { edge, at })
    if (!moved) break
  }
  await expect.poll(done).toBe(true)
}

const count = async (page: Page) => Number(await list(page).getAttribute('data-count'))

/**
 * The most messages a list holds of its own (the user's not written yet aside): the pages the view
 * meets, at most two of 50 for a view shorter than a page, one more each side, and the page it
 * holds below the zone (window.ts).
 */
const BOUND = 250

/** From now on, the most message rows the list has held in any frame (`most`). */
async function countEveryFrame(page: Page) {
  await page.evaluate(() => {
    const w = window as unknown as { most: number }
    w.most = 0
    const frame = () => {
      w.most = Math.max(w.most, document.querySelectorAll('[data-conversation-list] [data-row]').length)
      requestAnimationFrame(frame)
    }
    requestAnimationFrame(frame)
  })
}
const most = (page: Page) => page.evaluate(() => (window as unknown as { most: number }).most)

/** Signs in and waits for the page under its session, so that a new address keeps it. */
async function signedIn(page: Page, d: Daemon) {
  await signIn(page, d)
  await expect(page.locator('[data-level="one"]')).toBeVisible()
}

/** With what is between agents shown: a test of pages, of a count of rows, or of a row by its place on the wire. */
async function signedInWithAllMessages(page: Page, d: Daemon) {
  await signedIn(page, d)
  await page.evaluate(() => localStorage.setItem('workriver.next.agent-notices', 'show'))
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
  await checkJump(page, m)
}

async function checkJump(page: Page, m: { id: string }) {
  const row = page.locator(`[data-message="${m.id}"]`)
  await expect(row).toBeInViewport()
  await expect(row).toHaveAttribute('data-at', '')
  await expect(page.locator('[data-at]')).toHaveCount(1)
}

type MeasurementWindow = typeof window & {
  connect(): void
  released: boolean
  releasedBeforeNodes?: boolean
  renewed: Promise<void>
  errors: string[]
}

// WebKit delivers the renderer's resize before the nodes'. With a shared React root,
// measuring the nodes flushes the pending update and WebKit reports a resize error.
// Chromium passes even with a shared root: this ordering catches no regression there.
async function duringMeasurement(page: Page, d: Daemon, trigger: 'chat' | 'lines') {
  const { messages, at } = await longChannel(d)
  const target = messages.at(-1)!
  await signedIn(page, d)
  // Hold the graph until the pending read is ready. Release it inside the renderer's
  // first delivery: a round trip to the test process would miss that delivery.
  await page.addInitScript(trigger => {
    const w = window as MeasurementWindow
    w.errors = []
    window.addEventListener('error', e => w.errors.push(e.message))
    let ready!: () => void
    let release!: () => void
    let renew!: () => void
    w.released = false
    w.renewed = new Promise<void>(ok => (renew = ok))
    const pending = new Promise<void>(ok => (ready = ok))
    const measured = new Promise<void>(ok => {
      release = () => {
        w.released = true
        ok()
      }
    })
    let refreshing = false
    let intents = 0
    let machines = 0
    if (trigger === 'lines') {
      // The change stream's first event makes every view read again. Let it through
      // only once the initial line key and channel have mounted.
      const mounted = new Promise<void>(ok => (w.connect = ok))
      const fetch = window.fetch
      window.fetch = async (input, init) => {
        if (input === '/api/changes') {
          await mounted
          refreshing = true
        }
        return fetch(input, init)
      }
    }
    const json = Response.prototype.json
    Response.prototype.json = async function () {
      const body = await json.call(this)
      const url = new URL(this.url)
      if (trigger === 'chat' && url.pathname === '/api/chat' && url.searchParams.has('around')) {
        ready()
        await measured
      }
      if (refreshing && (/^\/api\/intents\/[^/]+$/.test(url.pathname) || url.pathname === '/api/machines')) {
        // The middle reads both in parallel. The title also reads the intent and
        // the sidebar reads machines, so either first answer can be another view's.
        if (url.pathname === '/api/machines') machines++
        else intents++
        if (intents === 2 && machines === 2) ready()
        await measured
      }
      if (url.pathname.endsWith('/tasks')) await pending
      return body
    }
    let row: Element | undefined
    const Observer = window.ResizeObserver
    window.ResizeObserver = class extends Observer {
      observe(el: Element, options?: ResizeObserverOptions) {
        super.observe(el, options)
        if (w.released && el === row) renew()
        if (!w.released && el.matches('[data-line-key] > div')) row = el
      }
      constructor(tell: ResizeObserverCallback) {
        super((entries, observer) => {
          if (entries.some(e => e.target.matches('.react-flow__node'))) w.releasedBeforeNodes ??= w.released
          if (!w.released && entries.some(e => e.target.matches('.react-flow__renderer'))) release()
          tell(entries, observer)
        })
      }
    }
  }, trigger)
  await page.goto(`${new URL(page.url()).origin}${at}#m-${target.id}`)
  if (trigger === 'lines') {
    await checkJump(page, target)
    await expect(page.locator('[data-line-key]')).toBeVisible()
    await expect(page.locator('[data-level="two"] h2')).toBeVisible()
    await page.evaluate(() => (window as MeasurementWindow).connect())
  }
  await expect(page.locator('.react-flow__node').first()).toBeInViewport()
  await expect.poll(() => page.evaluate(() => (window as MeasurementWindow).released)).toBe(true)
  if (trigger === 'lines') await page.evaluate(() => (window as MeasurementWindow).renewed)
  await checkJump(page, target)
  // The first notice of a node decides it for good.
  if (page.context().browser()!.browserType().name() === 'webkit') await expect.poll(() => page.evaluate(() => (window as MeasurementWindow).releasedBeforeNodes)).toBe(true)
  // once: what the page recorded.
  expect(await page.evaluate(() => (window as MeasurementWindow).errors)).toEqual([])
}

test('opening_a_channel_during_flow_measurement_reports_no_error', async ({ page, d }) => {
  await duringMeasurement(page, d, 'chat')
})

test('refreshing_the_line_key_during_flow_measurement_reports_no_error', async ({ page, d }) => {
  await duringMeasurement(page, d, 'lines')
})

test('a_jump_lands_on_the_newest_message', async ({ page, d }) => {
  // The newest is a card taller than the rows around it: drawn at its real size, in view.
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
  // Where a message is in the channel: the list's ends move by pages come (and dropped).
  const where = (id: string | null) => messages.findIndex(x => x.id === id)
  const top = where(await list(page).getAttribute('data-first'))
  // The reader turns the wheel up to the top (on, as a user goes on scrolling) and an older
  // page comes above.
  await wheelUntil(page, -2000, async () => where(await list(page).getAttribute('data-first')) < top, messages[0]!.id)
  // And at its bottom, a newer page below it: this list does not reach the newest.
  await expect(list(page)).not.toHaveAttribute('data-end', '')
  const bottom = where(await list(page).getAttribute('data-last'))
  await wheelUntil(page, 2000, async () => where(await list(page).getAttribute('data-last')) > bottom)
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
  await signedInWithAllMessages(page, d)
  // The jump's page is cut to a few messages, so the list draws rows near its top at once and
  // asks for the page above. The test reads that page before it gives the jump's page, and the
  // page's read of it is answered by that copy once the list has its first row: it comes above
  // while the list is opening at the message.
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
  // The page above is the list's top, and once every row has come the message is in view.
  await on.measured
  await expect(list(page)).toHaveAttribute('data-first', above!.messages[0]!.id)
  const at = page.locator(`[data-message="${m.id}"]`)
  await expect(at).toHaveAttribute('data-at', '')
  await settled(page)
  await expect(at).toBeInViewport()
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

fixedTest('a_tab_hidden_over_three_pages_catches_up_to_the_newest', async ({ page, d }) => {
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
  // Shown again: the newest drawn at the bottom, in view.
  await expect(list(page)).toHaveAttribute('data-last', cards[cards.length - 1]!)
  await expect(page.locator(`[data-message="${cards[cards.length - 1]}"]`)).toBeInViewport()
  await settled(page)
  // Page after page from where it stood, each once: three of 50, then the rest.
  const after = reads.filter(u => new URL(u).searchParams.has('after')).map(u => new URL(u).searchParams.get('after'))
  expect(after.length, 'page after page').toBeGreaterThanOrEqual(4)
  expect(new Set(after).size, 'no page read twice').toBe(after.length)
  // What it holds is the channel's newest messages, one run, each once, and no more than the pages
  // the view meets and one more (pages far above it were dropped on the way).
  await expect(async () => {
    const held = await list(page).locator('[data-message]').evaluateAll(rows => rows.map(r => (r as HTMLElement).dataset.message!))
    const all = (await whole(d, `project:${harbor.id}`)).map(m => m.id)
    expect(held.at(-1)).toBe(cards.at(-1))
    expect(held).toEqual(all.slice(all.length - held.length))
    expect(held.length).toBeLessThan(before + 151)
    expect(held.length).toBeLessThanOrEqual(BOUND)
  }).toPass()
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
  await signedInWithAllMessages(page, d)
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
  const scroller = list(page).locator('[data-scroller]')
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
  // The reader drags the view by its bar, the pointer still held. Up, 24 px a frame for a second,
  // on into the page that comes meanwhile, then still for a second. The row at the middle of
  // the view is noted before the page comes, and how far the reader moved the view.
  const moving = scroller.evaluate(async s => {
    const list = s.closest<HTMLElement>('[data-conversation-list]')!
    const held = Number(list.dataset.count)
    const frame = () => new Promise(ok => requestAnimationFrame(ok))
    const v = s.getBoundingClientRect()
    const kept = [...s.querySelectorAll<HTMLElement>('[data-message]')].find(x => x.getBoundingClientRect().bottom > v.top + v.height / 2)!.dataset.message!
    const at = () => s.querySelector(`[data-message="${kept}"]`)?.getBoundingClientRect().top ?? null
    const from = at()!
    let moved = 0
    for (let f = 0; f < 120; f++) {
      if (f < 60) {
        const was = s.scrollTop
        s.scrollTop -= 24
        moved += was - s.scrollTop
      }
      await frame()
    }
    const to = at()
    return { added: Number(list.dataset.count) - held, off: to === null ? null : Math.abs(to - from - moved), half: v.height / 2 }
  })
  await page.waitForTimeout(200)
  release()
  // once: what the page recorded while the view moved.
  const r = await moving
  await page.mouse.up()
  expect(r.added, 'the older page came while the view moved').toBe(50)
  // The row noted went as far as the reader moved the view, so the page put above took it nowhere.
  // This step used to take the reader's whole move back at once and look for the row in view. Such
  // a move can also drop the page above, and the view then jumps in WebKit: a known fault of WebKit
  // when a far page is dropped, left by the user's decision; the drop has its own test below.
  expect(r.off, 'the row is still drawn').not.toBeNull()
  expect(r.off!, 'how far the page put above moved the row').toBeLessThan(r.half)
})

/**
 * From now on, in every frame of the list in `page`: how many messages are in it twice, and how
 * many are hidden. Ended by `stop`.
 */
async function everyFrame(page: Page) {
  await list(page).locator('[data-scroller]').evaluate(s => {
    const w = window as unknown as { frames: { twice: number; hidden: number }[]; stop?: boolean }
    w.frames = []
    w.stop = false
    const frame = () => {
      const rows = [...s.querySelectorAll<HTMLElement>('[data-message]')]
      const ids = rows.map(r => r.dataset.message!)
      w.frames.push({
        twice: ids.length - new Set(ids).size,
        hidden: rows.filter(r => r.closest('[aria-hidden="true"]') !== null || getComputedStyle(r).visibility === 'hidden').length,
      })
    }
    // Each frame is read after the list's size observers have run, as it is painted: a size
    // observer made after the list's is told after it, once layout is done and before paint. A
    // probe whose width changes in every frame has it told in every frame.
    const probe = document.createElement('div')
    probe.style.cssText = 'position:fixed;left:0;top:0;height:1px;width:1px;visibility:hidden;pointer-events:none'
    document.body.append(probe)
    const painted = new ResizeObserver(frame)
    painted.observe(probe)
    const tick = () => {
      if (w.stop) {
        painted.disconnect()
        probe.remove()
        return
      }
      probe.style.width = probe.style.width === '1px' ? '2px' : '1px'
      requestAnimationFrame(tick)
    }
    requestAnimationFrame(tick)
  })
}

/** The message at the middle of the list's view: the row the reader is looking at. */
const looked = (page: Page) =>
  list(page)
    .locator('[data-scroller]')
    .evaluate(s => {
      const v = s.getBoundingClientRect()
      return [...s.querySelectorAll<HTMLElement>('[data-message]')].find(x => x.getBoundingClientRect().bottom > v.top + v.height / 2)!.dataset.message!
    })

/** Ten more frames, then the frames `everyFrame` saw (each as it was painted). */
async function framesSeen(page: Page) {
  return page.evaluate(async () => {
    for (let f = 0; f < 10; f++) await new Promise(ok => requestAnimationFrame(ok))
    const w = window as unknown as { frames: { twice: number; hidden: number }[]; stop: boolean }
    w.stop = true
    return w.frames
  })
}

test('a_page_put_above_is_drawn_once_where_it_stays_and_moves_nothing', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  const ended = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/projects/${harbor.id}/intents?state=ended`)
  const i1 = ended.items.find(i => i.no === 1)!
  await signedInWithAllMessages(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${i1.id}`)
  await expect(list(page)).toHaveAttribute('data-count', '50')
  await settled(page)
  // The older page is held until the reader has stopped, so that it comes while the view is still.
  let release!: () => void
  const held = new Promise<void>(ok => (release = ok))
  let asked = false
  await page.route('**/api/chat?*before=*', async r => {
    asked = true
    await held
    await r.continue()
  })
  await wheelUntil(page, -2000, () => asked)
  const kept = await looked(page)
  await everyFrame(page)
  release()
  await expect(list(page)).toHaveAttribute('data-count', '100')
  // In every frame: each message drawn once, in the list, never hidden. Once settled, the row
  // the reader looked at before the page came is in view.
  // once: what the page recorded, frame by frame.
  const frames = await framesSeen(page)
  expect(frames.filter(f => f.twice > 0 || f.hidden > 0)).toEqual([])
  await settled(page)
  await expect(page.locator(`[data-message="${kept}"]`)).toBeInViewport()
})

test('a_list_the_reader_brought_back_to_its_bottom_follows_a_new_message', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  await managersRestarted(d, harbor.id)
  expect((await whole(d, `project:${harbor.id}`)).length, 'more than a page: one comes above').toBeGreaterThan(50)
  // The new message's to-do, made beforehand: its start posts its card in the project's channel.
  const add = await d.api.post(`/api/projects/${harbor.id}/todos`, { title: 'Made-up to-do at the bottom' })
  await signedIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  const held = Number(await list(page).getAttribute('data-count'))
  const scroller = list(page).locator('[data-scroller]')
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

test('a_list_opens_at_its_newest', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  await managersRestarted(d, harbor.id)
  const all = await whole(d, `project:${harbor.id}`)
  await signedInWithAllMessages(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  // Rows that grow while it opens (Markdown drawn late) are followed: the newest is in view, at
  // the bottom.
  await expect(page.locator(`[data-message="${all[all.length - 1]!.id}"]`)).toBeInViewport()
  await expect.poll(() => list(page).locator('[data-scroller]').evaluate(e => e.scrollHeight - e.clientHeight - e.scrollTop)).toBeLessThanOrEqual(2)
})

test('a_list_at_its_bottom_follows_a_new_message_measured_late', async ({ page, d }) => {
  await measuredLate(page)
  const harbor = await project(d, 'harbor')
  await managersRestarted(d, harbor.id)
  const add = await d.api.post(`/api/projects/${harbor.id}/todos`, { title: 'Made-up to-do at the bottom' })
  await signedIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  const scroller = list(page).locator('[data-scroller]')
  const bottom = () => scroller.evaluate(e => e.scrollHeight - e.clientHeight - e.scrollTop)
  await expect.poll(bottom).toBeLessThanOrEqual(2)
  await page.evaluate(() => sessionStorage.setItem('late', ''))
  // A new message comes: drawn whole at the bottom, and the list stays at its bottom.
  const start = await d.api.post(`/api/todos/${add.body.todo.id}/start`)
  expect(start.status).toBe(200)
  await expect(page.locator(`[data-message="${start.body.card}"]`)).toBeInViewport({ ratio: 1 })
  await expect.poll(bottom).toBeLessThanOrEqual(2)
})

test('a_jump_measured_late_lands_on_its_message', async ({ page, d }) => {
  await measuredLate(page)
  const harbor = await project(d, 'harbor')
  const ended = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/projects/${harbor.id}/intents?state=ended`)
  const i1 = ended.items.find(i => i.no === 1)!
  const messages = await whole(d, `intent:${i1.id}`)
  await signedIn(page, d)
  await page.evaluate(() => sessionStorage.setItem('late', ''))
  const m = messages[Math.floor(messages.length / 2)]!
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${i1.id}#m-${m.id}`)
  const row = page.locator(`[data-message="${m.id}"]`)
  await expect(row).toHaveAttribute('data-at', '')
  // Once every late size has come, the message is in view.
  await settled(page)
  await expect(row).toBeInViewport()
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
  const scroller = list(page).locator('[data-scroller]')
  const gap = () => scroller.evaluate(e => e.scrollHeight - e.clientHeight - e.scrollTop)
  await expect.poll(gap).toBeLessThanOrEqual(2)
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
  // The sizes come late, one change after another; once every change has been told, the view is
  // still away from its bottom: the reader's turn let go of it.
  let told = -1
  await expect
    .poll(
      async () => {
        const was = told
        told = await page.evaluate(() => (window as unknown as { late?: number }).late ?? 0)
        return told > 0 && told === was
      },
      { intervals: [1000] },
    )
    .toBe(true)
  // once: what the page recorded, frame by frame.
  const gaps = await page.evaluate(() => (window as unknown as { gaps: [number, boolean][] }).gaps)
  const turn = gaps.findIndex(([, turned]) => turned)
  expect(turn, 'frames before the turn and after it').toBeGreaterThan(0)
  const after = gaps.slice(turn).map(([g]) => g)
  expect(Math.max(...after), 'the turn moved the view up').toBeGreaterThan(gaps[turn - 1]![0])
  // once: the end of the record above.
  expect(await gap(), 'where the view stands at the end').toBeGreaterThan(1)
})

test('a_reader_paging_up_by_a_key_is_let_go_and_a_new_message_does_not_move_the_view', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  await managersRestarted(d, harbor.id)
  const add = await d.api.post(`/api/projects/${harbor.id}/todos`, { title: 'Made-up to-do at the bottom' })
  await signedIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  const scroller = list(page).locator('[data-scroller]')
  const gap = () => scroller.evaluate(e => e.scrollHeight - e.clientHeight - e.scrollTop)
  await expect.poll(gap).toBeLessThanOrEqual(2)
  // The list has the focus and the reader pages up by the key.
  await scroller.focus()
  await page.keyboard.press('PageUp')
  await expect.poll(gap).toBeGreaterThan(100)
  await settled(page)
  // The row at the top of the view, and where it is.
  const kept = await scroller.evaluate(s => {
    const box = s.getBoundingClientRect().top
    const row = [...s.querySelectorAll<HTMLElement>('[data-message]')].find(x => x.getBoundingClientRect().bottom > box)!
    return { id: row.dataset.message! }
  })
  // A new message comes below: the view stays where the reader put it.
  const start = await d.api.post(`/api/todos/${add.body.todo.id}/start`)
  expect(start.status).toBe(200)
  await expect(list(page)).toHaveAttribute('data-last', start.body.card)
  await settled(page)
  await expect(page.locator(`[data-message="${start.body.card}"]`)).not.toBeInViewport()
  await expect(page.locator(`[data-message="${kept.id}"]`)).toBeInViewport()
})

/** The project's channel at rest at its newest, with the list's own measures. */
async function atNewest(page: Page, d: Daemon) {
  const harbor = await project(d, 'harbor')
  await managersRestarted(d, harbor.id)
  await signedIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  const scroller = list(page).locator('[data-scroller]')
  const gap = () => scroller.evaluate(e => e.scrollHeight - e.clientHeight - e.scrollTop)
  await expect.poll(gap).toBeLessThanOrEqual(2)
  return { scroller, gap, say: (text: string) => say(d, `project:${harbor.id}`, text) }
}

// Input that leaves the view at the newest lets nothing go (page.md 7.1).
for (const [input, dx, dy] of [
  ['a_wheel_turned_down', 0, 100],
  ['a_wheel_turned_sideways', 60, 0],
  ['the_down_key', 0, 0],
] as const)
  test(`${input}_at_the_newest_keeps_the_list_following`, async ({ page, d }) => {
    const { scroller, gap, say } = await atNewest(page, d)
    if (dx || dy) {
      const before = await wheelTurns(page)
      await scroller.hover()
      await page.mouse.wheel(dx, dy)
      await expect.poll(() => wheelTurns(page)).toBeGreaterThan(before)
    } else {
      await scroller.focus()
      await page.keyboard.press('ArrowDown')
    }
    const id = await say('Made-up message after the input')
    await expect(page.locator(`[data-message="${id}"]`)).toBeInViewport({ ratio: 1 })
    await settled(page)
    await expect.poll(gap).toBeLessThanOrEqual(2)
  })

test('a_reader_gone_up_by_the_wheel_is_not_moved_by_a_new_message', async ({ page, d }) => {
  const { scroller, gap, say } = await atNewest(page, d)
  await scroller.hover()
  await page.mouse.wheel(0, -400)
  await expect.poll(gap).toBeGreaterThan(100)
  await settled(page)
  // The row in the middle of the view, and where it is.
  const top = (id: string) => scroller.evaluate((s, id) => s.querySelector(`[data-message="${id}"]`)!.getBoundingClientRect().top - s.getBoundingClientRect().top, id)
  const kept = await looked(page)
  const was = await top(kept)
  await drawn(page, await say('Made-up message while the reader is up'))
  await settled(page)
  // once: at rest, the row is where it was.
  expect(Math.abs((await top(kept)) - was)).toBeLessThanOrEqual(1)
})

test('the_first_page_replaces_the_placeholder_while_typing_and_messages_continue', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  const place = `project:${harbor.id}`
  await signedInWithAllMessages(page, d)
  // Catch-up must not be what first draws the list. Hold it until the first page is visible.
  let ready!: (id: string) => void
  let release!: () => void
  let follow!: () => void
  const read = new Promise<string>(ok => (ready = ok))
  const first = new Promise<void>(ok => (release = ok))
  const shown = new Promise<void>(ok => (follow = ok))
  await page.route(u => u.pathname === '/api/chat', async route => {
    if (new URL(route.request().url()).searchParams.has('after')) {
      await shown
      return route.continue()
    }
    const response = await route.fetch()
    const body: ChatPage = await response.json()
    ready(body.messages.at(-1)!.id)
    await first
    await route.fulfill({ response })
  })
  await page.goto(`${d.origin}/p/${harbor.id}`)
  const last = await read
  const placeholder = page.locator('[data-conversation-title] ~ * [data-placeholder]')
  await expect(placeholder).toBeVisible()
  // A real controlled input update every frame, starting before the read is released.
  await page.locator('[data-box]').evaluate(box => {
    const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!
    let n = 0
    function type() {
      if (document.querySelector('[data-conversation-list]')) return
      set.call(box, `typing ${++n}`)
      box.dispatchEvent(new Event('input', { bubbles: true }))
      requestAnimationFrame(type)
    }
    type()
  })
  await say(d, place, 'During the first read')
  release()
  try {
    do {
      // Pace the stream by the page's unread reads, which continue even with catch-up held.
      const reading = page.waitForResponse(r => {
        const u = new URL(r.url())
        return u.pathname === '/api/unread' && u.searchParams.get('place') === place
      })
      await say(d, place, 'While typing')
      await reading
    } while (!(await list(page).isVisible()))
    await expect(list(page)).toHaveAttribute('data-last', last)
    await expect(placeholder).toHaveCount(0)
    await expect(page.locator('[data-box]')).toHaveValue(/^typing /)
  } finally {
    follow()
  }
  // Catch-up can advance by several pages and drop the earliest new messages.
  await expect(list(page)).not.toHaveAttribute('data-last', last)
  await page.unrouteAll({ behavior: 'ignoreErrors' })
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

test('the_filtered_list_keeps_its_place_at_the_top_and_reads_through_empty_pages_both_ways', async ({ page, d }) => {
  const { messages, at } = await longChannel(d)
  await signedIn(page, d)
  // Keep the service's positions. Leave twenty visible rows in each of three pages,
  // with whole pages of notices between them and above the oldest visible row.
  const visible = new Set([350, 200, 20].flatMap(n => messages.slice(-n).slice(0, 20).map(m => m.id)))
  const first = messages.at(-350)!.id
  const last = messages.at(-1)!.id
  let release!: () => void
  const held = new Promise<void>(ok => (release = ok))
  const empty = { before: 0, after: 0 }
  let reachedTop = false
  await page.route(u => u.pathname === '/api/chat' || u.pathname === '/api/messages', async route => {
    const response = await route.fetch()
    const body = await response.json()
    const rows: Message[] = body.messages ?? body.items
    for (const m of rows) {
      if (visible.has(m.id)) Object.assign(m, { recipient: null })
      else Object.assign(m, { author: { kind: 'system' }, recipient: 'teamlead', replies: 0, replies_shown: 0 })
    }
    if (body.messages && rows.length && rows.every(m => !visible.has(m.id))) {
      const q = new URL(route.request().url()).searchParams
      if (q.has('before')) empty.before++
      if (q.has('after')) empty.after++
      if (rows[0]!.id === messages.at(-400)!.id) await held
      if (rows[0]!.id === messages[0]!.id) reachedTop = true
    }
    await route.fulfill({ response, json: body })
  })
  await page.goto(`${d.origin}${at}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  await expect(list(page)).toHaveAttribute('data-first', messages.at(-20)!.id)
  const scroller = list(page).locator('[data-scroller]')
  await wheelUntil(page, -2000, async () =>
    (await list(page).getAttribute('data-first')) === first && await scroller.evaluate(s => s.scrollTop <= 0), first)
  await expect(list(page)).not.toHaveAttribute('data-end', '')
  const row = list(page).locator(`[data-message="${first}"]`)
  const top = () => row.evaluate(r => r.getBoundingClientRect().top - r.closest('[data-scroller]')!.getBoundingClientRect().top)
  await expect(row).toBeInViewport()
  const y = await top()
  release()
  await expect.poll(() => reachedTop).toBe(true)
  await settled(page)
  // once: at rest, the row is still where it was.
  expect(Math.abs(await top() - y)).toBeLessThanOrEqual(2)
  await expect(list(page)).toHaveAttribute('data-first', first)
  await wheelUntil(page, 2000, async () =>
    (await list(page).getAttribute('data-end')) === '' && await scroller.evaluate(s => s.scrollHeight - s.clientHeight - s.scrollTop <= 1))
  await expect(list(page).locator(`[data-message="${last}"]`)).toBeInViewport()
  expect(empty.before).toBeGreaterThan(0)
  expect(empty.after).toBeGreaterThan(0)
  await page.unrouteAll({ behavior: 'ignoreErrors' })
})

test('a_long_read_holds_a_bounded_number_of_rows_and_reads_them_again_on_the_way_back', async ({ page, d }) => {
  test.setTimeout(180_000)
  // harbor's first intent, ended: some 430 messages, nine pages.
  const harbor = await project(d, 'harbor')
  const ended = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/projects/${harbor.id}/intents?state=ended`)
  const i1 = ended.items.find(i => i.no === 1)!
  const messages = await whole(d, `intent:${i1.id}`)
  await signedInWithAllMessages(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${i1.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  await countEveryFrame(page)
  // The page reads: those that brought rows. A list at the newest also asks after its last row
  // when a notice comes (reads.ts), and is told nothing new: that is no page read.
  const reads: URL[] = []
  page.on('response', async r => {
    if (!r.url().includes('/api/chat?')) return
    const body = (await r.json().catch(() => undefined)) as ChatPage | undefined
    if (body?.messages?.length) reads.push(new URL(r.url()))
  })
  // Up to the oldest: the pages below the view are dropped on the way, the list no longer
  // reaches the newest.
  await wheelUntil(page, -2000, async () => (await list(page).getAttribute('data-first')) === messages[0]!.id, messages[0]!.id)
  await expect(list(page)).not.toHaveAttribute('data-end', '')
  // Back down to the newest: the pages dropped are read again, from the positions kept.
  await wheelUntil(page, 2000, async () => (await list(page).getAttribute('data-end')) === '' && (await list(page).getAttribute('data-last')) === messages[messages.length - 1]!.id)
  await expect.poll(() => reads.filter(u => u.searchParams.has('after')).length, 'pages read again on the way back').toBeGreaterThanOrEqual(5)
  // Each read once on the way: no position read twice either way.
  for (const way of ['before', 'after']) {
    const at = reads.filter(u => u.searchParams.has(way)).map(u => u.searchParams.get(way))
    expect(new Set(at).size, `no ${way} read twice`).toBe(at.length)
  }
  // once: what the page recorded.
  expect(await most(page), 'the most rows held in a frame').toBeLessThanOrEqual(BOUND)
})

test('a_far_page_dropped_moves_nothing_in_view', async ({ page, d }) => {
  test.setTimeout(120_000)
  const harbor = await project(d, 'harbor')
  const ended = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/projects/${harbor.id}/intents?state=ended`)
  const i1 = ended.items.find(i => i.no === 1)!
  const messages = await whole(d, `intent:${i1.id}`)
  await signedIn(page, d)
  // Opened at an old message: the list goes on below it as the reader goes down, and drops the
  // pages it leaves far above.
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${i1.id}#m-${messages[60]!.id}`)
  await expect(page.locator(`[data-message="${messages[60]!.id}"]`)).toBeInViewport()
  await settled(page)
  const first = await list(page).getAttribute('data-first')
  // The reader goes down 40 px at a time (the wheel's turn told first, as a reader's comes). The
  // row at the view's middle is noted before each step; once a page has been dropped above and
  // the list has settled, that row is still in view.
  // once: what the page recorded on the way down.
  const r = await list(page).locator('[data-scroller]').evaluate(async s => {
    const frame = () => new Promise(ok => requestAnimationFrame(ok))
    const list = s.closest<HTMLElement>('[data-conversation-list]')!
    s.dispatchEvent(new WheelEvent('wheel', { deltaY: 1, bubbles: true }))
    const lost: string[] = []
    let drops = 0
    for (let step = 0; step < 1500 && drops < 3; step++) {
      if (s.scrollHeight - s.clientHeight - s.scrollTop < 41) {
        if (list.dataset.end === '') break
        await frame()
        continue
      }
      const v = s.getBoundingClientRect()
      const middle = document.elementFromPoint(v.left + v.width / 2, v.top + v.height / 2)!.closest<HTMLElement>('[data-row]')!
      const was = list.dataset.first
      s.scrollTop += 40
      for (let f = 0; f < 2; f++) await frame()
      if (list.dataset.first === was) continue
      drops++
      for (let f = 0; f < 10; f++) await frame()
      const at = middle.getBoundingClientRect()
      if (!middle.isConnected || at.bottom <= v.top || at.top >= v.bottom) lost.push(middle.dataset.row!)
    }
    return { lost, drops }
  })
  await expect(list(page)).not.toHaveAttribute('data-first', first!)
  expect(r.drops, 'pages dropped above on the way down').toBeGreaterThan(0)
  expect(r.lost, 'rows out of view after a page was dropped above them').toEqual([])
  await expect(async () => {
    const n = await count(page)
    expect(n).toBeGreaterThan(0)
    expect(n).toBeLessThanOrEqual(BOUND)
  }).toPass()
})

/** The browser keeps no row in place by itself, as WebKit now and then does: only the page does. */
const keepsNoRows = (page: Page) => page.addStyleTag({ content: '[data-scroller] { overflow-anchor: none !important }' })

// A page below comes only once the reader is at the end of what is held: less is left below the view
// than a page dropped above is high.
for (const anchored of [true, false])
test(`a_reader_going_down_to_the_newest_keeps_their_rows_while_each_page_below_comes_late${anchored ? '' : '_where_the_browser_keeps_none'}`, async ({ page, d }) => {
  test.setTimeout(120_000)
  const harbor = await project(d, 'harbor')
  const ended = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/projects/${harbor.id}/intents?state=ended`)
  const i1 = ended.items.find(i => i.no === 1)!
  const messages = await whole(d, `intent:${i1.id}`)
  await signedIn(page, d)
  // A page asked for below waits until the reader is at the end of what is held.
  let asked: (() => void)[] = []
  await page.route(u => u.pathname === '/api/chat' && u.searchParams.has('after'), async r => {
    await new Promise<void>(ok => asked.push(ok))
    await r.continue()
  })
  await page.exposeFunction('letCome', () => {
    asked.forEach(ok => ok())
    asked = []
  })
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${i1.id}#m-${messages[100]!.id}`)
  await expect(page.locator(`[data-message="${messages[100]!.id}"]`)).toBeInViewport()
  if (!anchored) await keepsNoRows(page)
  await settled(page)
  // The row at the view's middle is noted before each step, 40 px down or a page's coming; a page
  // dropped meanwhile has ten frames more to settle; then that row is still in view.
  // once: what the page recorded on the way down.
  const r = await list(page).locator('[data-scroller]').evaluate(async s => {
    const { letCome } = window as unknown as { letCome: () => Promise<void> }
    const frame = () => new Promise(ok => requestAnimationFrame(ok))
    const list = s.closest<HTMLElement>('[data-conversation-list]')!
    s.dispatchEvent(new WheelEvent('wheel', { deltaY: 1, bubbles: true }))
    const lost: string[] = []
    let drops = 0
    let came = 0
    let most = 0
    for (;;) {
      const end = s.scrollHeight - s.clientHeight - s.scrollTop < 1
      if (end && list.dataset.end === '') return { lost, drops, came, most }
      const v = s.getBoundingClientRect()
      const middle = document.elementFromPoint(v.left + v.width / 2, v.top + v.height / 2)!.closest<HTMLElement>('[data-row]')!
      const { first, last } = list.dataset
      if (end) {
        while (list.dataset.last === last) {
          await letCome()
          await frame()
        }
        came++
      } else s.scrollTop += 40
      for (let f = 0; f < 2; f++) await frame()
      if (list.dataset.first !== first) {
        drops++
        for (let f = 0; f < 10; f++) await frame()
      }
      most = Math.max(most, s.querySelectorAll('[data-row]').length)
      const at = middle.getBoundingClientRect()
      if (!middle.isConnected || at.bottom <= v.top || at.top >= v.bottom) lost.push(middle.dataset.row!)
    }
  })
  expect(r.came, 'pages that came at the end of what was held').toBeGreaterThan(0)
  expect(r.drops, 'pages dropped above on the way down').toBeGreaterThan(1)
  expect(r.lost, 'rows out of view after a step').toEqual([])
  expect(r.most).toBeLessThanOrEqual(BOUND)
  await expect(list(page)).toHaveAttribute('data-last', messages.at(-1)!.id)
})

/** The conversation's reads from now on, for two seconds of nobody touching the page. */
/** A message the user posts in `place` through the service: its id. */
async function say(d: Daemon, place: string, text: string): Promise<string> {
  const r = await d.api.post<{ message: { id: string } }>(`/api/chat/post`, { place, text })
  expect(r.status).toBe(200)
  return r.body.message.id
}

/** The row of message `id` is drawn. */
const drawn = (page: Page, id: string) => expect(page.locator(`[data-message="${id}"]`)).toBeAttached()

async function askedAtRest(page: Page) {
  const asked: string[] = []
  const on = (r: Request) => r.url().includes('/api/chat?') && asked.push(r.url())
  page.on('request', on)
  await page.waitForTimeout(2000)
  page.off('request', on)
  return asked
}

test('a_pointer_held_on_a_control_in_a_row_lets_nothing_go_while_messages_come', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  const place = `project:${harbor.id}`
  await signedIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  const scroller = list(page).locator('[data-scroller]')
  const gap = () => scroller.evaluate(e => e.scrollHeight - e.clientHeight - e.scrollTop)
  // The reader presses a control in the bottom row and holds it: the view does not move, so
  // nothing is let go, and a message that comes meanwhile is followed.
  const control = list(page).locator('[data-message] button:visible').last()
  await expect(control).toBeInViewport()
  const b = (await control.boundingBox())!
  await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2)
  await page.mouse.down()
  await drawn(page, await say(d, place, 'Made-up message while a control is held'))
  await settled(page)
  await expect.poll(gap, 'followed while held').toBeLessThanOrEqual(2)
  // Released away from the control, so nothing is clicked: the next message is followed too.
  await page.mouse.move(b.x + b.width / 2, 5)
  await page.mouse.up()
  await drawn(page, await say(d, place, 'Made-up message after it was released'))
  await settled(page)
  await expect.poll(gap, 'followed after').toBeLessThanOrEqual(2)
})

test('a_control_focused_above_the_view_stays_in_view_while_messages_come', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  await signedIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  // A control in a row above the view gets the focus (a script, or the keyboard): the browser
  // brings it into view. That move is not the list's, so it is the reader's: the bottom is let
  // go, and the messages that come do not take the focused control out of view.
  const top = await list(page).locator('[data-scroller]').evaluate(e => e.getBoundingClientRect().top)
  const controls = list(page).locator('[data-message] button')
  // once: the control the steps below are about.
  const k = await controls.evaluateAll((bs, top) => bs.findLastIndex(b => b.getBoundingClientRect().height > 0 && b.getBoundingClientRect().bottom < top), top)
  expect(k, 'a control above the view').toBeGreaterThanOrEqual(0)
  const control = controls.nth(k)
  await control.focus()
  await expect(control).toBeInViewport()
  await drawn(page, await say(d, `project:${harbor.id}`, 'Made-up message after a control was focused'))
  await settled(page)
  await expect(control).toBeInViewport()
  // once: it still has the focus; not that it gets it back.
  expect(await control.evaluate(c => document.activeElement === c)).toBe(true)
})

test('the_row_drawn_for_a_message_sent_is_the_row_of_the_message_written', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  await signedIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  // The post is held, so the row drawn from the draft is there to be looked at first.
  let release!: () => void
  const held = new Promise<void>(ok => (release = ok))
  await page.route('**/api/chat/post', async r => {
    await held
    await r.continue()
  })
  await page.locator('[data-box]').fill('Made-up message sent from the box')
  const posted = page.waitForResponse('**/api/chat/post')
  await page.locator('[data-box]').press('ControlOrMeta+Enter')
  const drawn = await list(page).locator('[data-row^="draft:"]').elementHandle()
  expect(drawn, 'the row drawn from the draft').not.toBeNull()
  // A new draft keeps the channel open when the first post is confirmed.
  await page.locator('[data-box]').fill('A second topic')
  release()
  // The message written, as the service answered the post (others may come after it: the
  // service's own word that it did not reach the manager, for one).
  const written = ((await (await posted).json()) as { message: { id: string } }).message.id
  // Once written, the message's row is the same element: the reader's row held across the
  // change is not lost with it.
  let now: { connected: boolean; row: string | null } | undefined
  await expect.poll(async () => (now = await drawn!.evaluate(r => ({ connected: r.isConnected, row: r.getAttribute('data-row') }))).row?.startsWith('draft:')).toBe(false)
  // once: what passed above.
  expect(now).toEqual({ connected: true, row: written })
  await expect(page.locator('[data-box]')).toHaveValue('A second topic')
})

fixedTest('a_list_gone_far_up_goes_back_to_the_newest', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  const ended = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/projects/${harbor.id}/intents?state=ended`)
  const i1 = ended.items.find(i => i.no === 1)!
  const all = await whole(d, `intent:${i1.id}`)
  await signedInWithAllMessages(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${i1.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  // Up to the oldest: the newest pages are dropped on the way.
  await wheelUntil(page, -2000, async () => (await list(page).getAttribute('data-first')) === all[0]!.id, all[0]!.id)
  await settled(page)
  await expect(list(page)).not.toHaveAttribute('data-end', '')
  // Nothing came meanwhile, and the newest was seen before: nothing is marked.
  await expect(list(page).locator('[data-to-newest]')).not.toHaveAttribute('data-heard', '')
  // To the newest: read anew from the newest, at its bottom.
  await list(page).locator('[data-to-newest]').click()
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  await expect(page.locator(`[data-message="${all[all.length - 1]!.id}"]`)).toBeInViewport()
  await expect(list(page).locator('[data-to-newest]')).toHaveCount(0)
})

fixedTest('a_list_gone_up_again_before_its_next_page_came_marks_nothing', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  const ended = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/projects/${harbor.id}/intents?state=ended`)
  const i1 = ended.items.find(i => i.no === 1)!
  await signedInWithAllMessages(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${i1.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  const to = list(page).locator('[data-to-newest]')
  // The newest is seen; then up until its page is dropped.
  await wheelUntil(page, -600, async () => (await to.count()) > 0, 'none')
  const row = list(page).locator(`[data-message="${await looked(page)}"]`)
  const last = (await list(page).getAttribute('data-last'))!
  // Down to the last row held, while the page after it is on its way; then up again, half a view
  // past where the reader was: the page comes, and is dropped at once.
  const next = await held(page, u => u.pathname === '/api/chat' && u.searchParams.has('after'))
  await wheelUntil(page, 600, () => list(page).locator('[data-row]').last().evaluate(r => r.getBoundingClientRect().bottom <= r.closest('[data-scroller]')!.getBoundingClientRect().bottom + 1))
  await expect.poll(next.waiting).toBe(1)
  // (The row's own page went too, above the view, and is read again on the way.)
  await wheelUntil(page, -600, async () => (await row.count()) > 0 && (await row.evaluate(r => r.getBoundingClientRect().bottom > r.closest('[data-scroller]')!.getBoundingClientRect().bottom)), 'none')
  // Watched before the page is let go: it can come and go within a frame.
  const watch = await list(page).evaluateHandle(
    (el, last) => ({
      dropped: new Promise<void>(ok =>
        new MutationObserver((_, o) => {
          if (el.getAttribute('data-last') !== last) return
          o.disconnect()
          ok()
        }).observe(el, { attributeFilter: ['data-last'] }),
      ),
    }),
    last,
  )
  next.letGo()
  await watch.evaluate(w => w.dropped)
  await expect(to).toBeVisible()
  await expect(to).not.toHaveAttribute('data-heard', '')
})

test('a_list_away_from_the_newest_goes_back_to_it_and_a_message_sent_there_is_drawn_there', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  await managersRestarted(d, harbor.id)
  const place = `project:${harbor.id}`
  const first = (await whole(d, place))[0]!.id
  await signedIn(page, d)
  // A jump to the channel's oldest message: the list does not reach the newest.
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}#m-${first}`)
  await expect(page.locator(`[data-message="${first}"]`)).toHaveAttribute('data-at', '')
  await expect(list(page)).not.toHaveAttribute('data-end', '')
  const to = list(page).locator('[data-to-newest]')
  await expect(to).toBeVisible()
  // A message comes: the control is marked (by any notice of messages: the service's own may
  // have marked it already); the message is not drawn there.
  const away = await say(d, place, 'Made-up message while the reader is away')
  await expect(to).toHaveAttribute('data-heard', '')
  await expect(page.locator(`[data-message="${away}"]`)).toHaveCount(0)
  // To the newest: the list read anew from the newest, at its bottom, the message in view.
  await to.click()
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  await expect(page.locator(`[data-message="${away}"]`)).toBeInViewport()
  await expect(to).toHaveCount(0)
  // Away again (a jump inside the page), and a message sent from the box: read from the newest,
  // its row drawn at the bottom.
  await page.evaluate(id => {
    window.history.pushState(null, '', `${location.pathname}#m-${id}`)
    window.dispatchEvent(new Event('workriver:address'))
  }, first)
  await expect(page.locator(`[data-message="${first}"]`)).toHaveAttribute('data-at', '')
  await expect(list(page)).not.toHaveAttribute('data-end', '')
  await page.locator('[data-box]').fill('Made-up message sent from a list away from the newest')
  await page.locator('[data-box]').press('ControlOrMeta+Enter')
  await expect(page.locator('[data-back]')).toBeVisible()
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  await expect(list(page).locator('[data-message]', { hasText: 'Made-up message sent from a list away from the newest' })).toBeInViewport()
})

test('a_list_with_a_message_pending_still_reads_its_older_pages', async ({ page, d }) => {
  test.setTimeout(120_000)
  const harbor = await project(d, 'harbor')
  const all = await whole(d, `project:${harbor.id}`)
  await signedIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  // The post is held: the row drawn from the draft stays below the list read.
  let release!: () => void
  const held = new Promise<void>(ok => (release = ok))
  await page.route('**/api/chat/post', async r => {
    await held
    await r.continue()
  })
  await page.locator('[data-box]').fill('Made-up message pending while the reader goes up')
  await page.locator('[data-box]').press('ControlOrMeta+Enter')
  await expect(list(page).locator('[data-row^="draft:"]')).toHaveCount(1)
  // Up to the oldest: each page above is read, the draft's row notwithstanding.
  await wheelUntil(page, -2000, async () => (await list(page).getAttribute('data-first')) === all[0]!.id, all[0]!.id)
  release()
})

fixedTest('a_list_at_rest_asks_nothing_after_messages_came_one_at_a_time', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  await signedIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  // Fifteen messages, one at a time: the list catches each up as a page of one row.
  for (let k = 1; k <= 15; k++) {
    await drawn(page, await say(d, `project:${harbor.id}`, `Made-up message ${k} of fifteen`))
  }
  // Nobody touches the page: it comes to rest, and then asks the service nothing.
  await settled(page)
  expect(await askedAtRest(page)).toEqual([])
})

test('a_list_whose_pages_are_shorter_than_its_view_comes_to_rest_wherever_it_stands', async ({ page, d }) => {
  test.setTimeout(180_000)
  const harbor = await project(d, 'harbor')
  // Many one-line messages: pages of 50 rows, shorter than a view made taller than them. The
  // service answers each with a line of its own, a while after: all of them come before the page
  // opens, so that what it reads at rest is its own doing alone.
  const place = `project:${harbor.id}`
  const answers = (rows: Message[]) => rows.filter(m => m.author.kind === 'system').length
  await managersRestarted(d, harbor.id)
  const initial = await whole(d, place)
  const oldest = initial[0]!.id
  for (let k = 1; k <= 160; k++) {
    const posted = await d.api.post(`/api/chat/post`, { place, text: `Line ${k}` })
    expect(posted.status).toBe(200)
  }
  await expect.poll(async () => answers(await whole(d, place))).toBeGreaterThanOrEqual(answers(initial) + 160)
  await signedIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  const scroller = list(page).locator('[data-scroller]')
  const { fifty, around } = await scroller.evaluate(s => {
    const rows = [...s.querySelectorAll('[data-message]')].slice(-50)
    return { fifty: rows.at(-1)!.getBoundingClientRect().bottom - rows[0]!.getBoundingClientRect().top, around: window.innerHeight - s.clientHeight }
  })
  await page.setViewportSize({ width: 1280, height: Math.ceil(fifty + around + 100) })
  await settled(page)
  // once: the view at rest, against the rows measured above.
  const view = await scroller.evaluate(s => s.clientHeight)
  expect(view, 'the view is taller than 50 rows').toBeGreaterThan(fifty)
  // Up a third of a view at a time: at each place the list comes to rest, then asks nothing.
  await scroller.hover()
  const before = await wheelTurns(page)
  const turns = 12
  for (let k = 0; k < turns; k++) {
    await page.mouse.wheel(0, -Math.round(view / 3))
    await settled(page)
  }
  // A lull in requests can include an older page still on its way. After the
  // last wheel reaches the page, the list owes reads until the upper zone is
  // filled (one view above this one, page.md 7.1) or the oldest row is drawn.
  await expect.poll(() => wheelTurns(page)).toBeGreaterThanOrEqual(before + turns)
  await expect.poll(() => scroller.evaluate((s, oldest) => {
    const first = s.querySelector<HTMLElement>('[data-rows] > [data-row]')!
    return first.dataset.row === oldest || first.getBoundingClientRect().top <= s.getBoundingClientRect().top - s.clientHeight
  }, oldest)).toBe(true)
  expect(await askedAtRest(page)).toEqual([])
})

test('a_selection_holds_its_pages_until_it_is_collapsed_and_the_reads_go_on', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  const ended = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/projects/${harbor.id}/intents?state=ended`)
  const i1 = ended.items.find(i => i.no === 1)!
  await signedInWithAllMessages(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${i1.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  // The reader selects the text of the newest message that has one (a card has none).
  const newest = (await list(page).locator('[data-message]:has([data-text])').last().getAttribute('data-message'))!
  // once: what this act selected.
  const text = await page.locator(`[data-message="${newest}"] [data-text]`).evaluate(t => {
    const r = document.createRange()
    r.selectNodeContents(t)
    document.getSelection()!.removeAllRanges()
    document.getSelection()!.addRange(r)
    return document.getSelection()!.toString()
  })
  expect(text.length).toBeGreaterThan(0)
  // Up as far as the list goes: the pages are read on the way, and the selected row's page and
  // those between it and the view are kept.
  const all = await whole(d, `intent:${i1.id}`)
  expect(all.length, 'more pages than the zone holds').toBeGreaterThan(200)
  await wheelUntil(page, -2000, async () => (await list(page).getAttribute('data-first')) === all[0]!.id, all[0]!.id)
  await settled(page)
  await expect(page.locator(`[data-message="${newest}"]`)).toBeAttached()
  // once: it is still selected.
  expect(await page.evaluate(() => document.getSelection()!.toString())).toBe(text)
  // The selection collapsed: the far page goes at the next move.
  await page.evaluate(() => document.getSelection()!.removeAllRanges())
  await page.mouse.wheel(0, 300)
  await expect(page.locator(`[data-message="${newest}"]`)).not.toBeAttached()
})

test('a_control_focused_in_a_row_stops_no_read', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  const ended = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/projects/${harbor.id}/intents?state=ended`)
  const i1 = ended.items.find(i => i.no === 1)!
  await signedInWithAllMessages(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${i1.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  // A control in a row near the bottom has the focus (as a clicked button keeps it in Chromium;
  // focused here without acting on it) and the reader goes up: the focus holds no page, and the
  // reads go on past the pages around the view.
  const control = list(page).locator('[data-message] button:visible').last()
  await control.focus()
  await expect(control).toBeFocused()
  const all = await whole(d, `intent:${i1.id}`)
  expect(all.length, 'more pages than the zone holds').toBeGreaterThan(200)
  await wheelUntil(page, -2000, async () => (await list(page).getAttribute('data-first')) === all[0]!.id, all[0]!.id)
  await settled(page)
})

/** A jump inside the page (as a link of the page goes) to message `id` of the conversation shown. */
async function jumpInside(page: Page, id: string) {
  await page.evaluate(id => {
    window.history.pushState(null, '', `${location.pathname}${location.search}#m-${id}`)
    window.dispatchEvent(new Event('workriver:address'))
  }, id)
  const row = page.locator(`[data-message="${id}"]`)
  await expect(row).toHaveAttribute('data-at', '')
  await settled(page)
  await expect(row).toBeInViewport()
}

test('a_jump_lands_on_a_message_the_list_holds_and_on_one_it_does_not', async ({ page, d }) => {
  const { messages, at } = await longChannel(d)
  await signedIn(page, d)
  await page.goto(`${new URL(page.url()).origin}${at}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  // One the list holds and draws, out of view above: to nobody, for one between agents is folded.
  // Then one far up, which it does not hold.
  const held = messages.slice(0, -29).findLast(m => m.kind === 'text' && m.recipient === null)!.id
  await expect(page.locator(`[data-message="${held}"]`)).toBeAttached()
  await expect(page.locator(`[data-message="${held}"]`)).not.toBeInViewport()
  await jumpInside(page, held)
  const far = messages[20]!.id
  await expect(page.locator(`[data-message="${far}"]`)).toHaveCount(0)
  await jumpInside(page, far)
})

test('a_reader_at_the_bottom_still_follows_once_a_page_above_was_dropped', async ({ page, d }) => {
  test.setTimeout(120_000)
  const harbor = await project(d, 'harbor')
  const place = `project:${harbor.id}`
  const root = await say(d, place, 'Made-up root of a thread that grows')
  const reply = async (text: string) => (await d.api.post<{ message: { id: string } }>('/api/chat/post', { place, root, text })).body.message.id
  const early = await reply('Made-up early reply')
  for (let k = 1; k <= 130; k++) await reply(`Made-up reply ${k}`)
  await signedIn(page, d)
  const { origin } = new URL(page.url())
  await page.goto(`${origin}/p/${harbor.id}?thread=${root}`)
  await expect(list(page).locator('[data-message]').last()).toBeInViewport()
  await settled(page)
  await keepsNoRows(page)
  // The replies come one at a time under a reader at the bottom, until the first page has gone above.
  const first = await list(page).getAttribute('data-first')
  await expect(async () => {
    const id = await reply('Made-up reply at the bottom')
    await expect(page.locator(`[data-message="${id}"]`)).toBeInViewport()
    expect(await list(page).getAttribute('data-first')).not.toBe(first)
  }).toPass({ intervals: [0], timeout: 60_000 })
  for (let k = 0; k < 3; k++) {
    const id = await reply('Made-up reply after the drop')
    await expect(page.locator(`[data-message="${id}"]`)).toBeInViewport()
  }
  // From an early reply down to the newest: the page puts the reader's row back on the way. That
  // is not taken for the reader going up: at the bottom the next reply is followed.
  await page.goto('about:blank')
  await page.goto(`${origin}/p/${harbor.id}?thread=${root}#m-${early}`)
  await expect(page.locator(`[data-message="${early}"]`)).toBeInViewport()
  await settled(page)
  await keepsNoRows(page)
  // once: how often the position was written up, by the page alone, on the way down. In steps
  // of 40 px that was 660 frames, and in WebKit on a slow CI machine over a minute of the test's two.
  const back = await list(page).locator('[data-scroller]').evaluate(async s => {
    const list = s.closest<HTMLElement>('[data-conversation-list]')!
    s.dispatchEvent(new WheelEvent('wheel', { deltaY: 1, bubbles: true }))
    let back = 0
    while (list.dataset.end !== '' || s.scrollHeight - s.clientHeight - s.scrollTop >= 1) {
      const was = (s.scrollTop += 200)
      await new Promise(ok => requestAnimationFrame(ok))
      if (s.scrollTop < was - 100) back++
    }
    return back
  })
  expect(back).toBeGreaterThan(0)
  for (let k = 0; k < 3; k++) {
    const id = await reply('Made-up reply once down again')
    await expect(page.locator(`[data-message="${id}"]`)).toBeInViewport()
  }
})

test('a_row_that_grows_and_so_drops_a_page_reports_no_error_and_moves_nothing', async ({ page, d }) => {
  test.setTimeout(120_000)
  const harbor = await project(d, 'harbor')
  const ended = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/projects/${harbor.id}/intents?state=ended`)
  const i1 = ended.items.find(i => i.no === 1)!
  const messages = await whole(d, `intent:${i1.id}`)
  await signedIn(page, d)
  await page.addInitScript(() => {
    const errors: string[] = []
    Object.assign(window, { errors })
    window.addEventListener('error', e => errors.push(e.message))
  })
  const { origin } = new URL(page.url())
  // Down 40 px at a time from an old message, until a page is dropped above; or, told the last row of
  // that page, until it is within 40 px of being dropped, and then the row after it grows by 60.
  const down = async (before?: string) => {
    await page.goto('about:blank')
    await page.goto(`${origin}/p/${harbor.id}/i/${i1.id}#m-${messages[60]!.id}`)
    await expect(page.locator(`[data-message="${messages[60]!.id}"]`)).toBeInViewport()
    await settled(page)
    return await list(page).locator('[data-scroller]').evaluate(async (s, before) => {
      const frame = () => new Promise(ok => requestAnimationFrame(ok))
      const rows = () => [...s.querySelectorAll<HTMLElement>('[data-row]')]
      const list = s.closest<HTMLElement>('[data-conversation-list]')!
      const { first } = list.dataset
      s.dispatchEvent(new WheelEvent('wheel', { deltaY: 1, bubbles: true }))
      const v = s.getBoundingClientRect()
      for (;;) {
        const had = rows()
        if (before !== undefined) {
          const k = had.findIndex(r => r.dataset.row === before)
          const left = had[k]!.getBoundingClientRect().bottom - (v.top - s.clientHeight)
          if (left > 0 && left <= 40 && list.dataset.end !== '') {
            // The page below is in, or the page above would stay for another reason than its place.
            const middle = document.elementFromPoint(v.left + v.width / 2, v.top + v.height / 2)!.closest<HTMLElement>('[data-row]')!
            const at = middle.getBoundingClientRect().top
            had[k + 1]!.style.paddingBottom = '60px'
            for (let f = 0; f < 20; f++) await frame()
            return { before, dropped: list.dataset.first !== first, moved: Math.abs(middle.getBoundingClientRect().top - at) }
          }
        }
        s.scrollTop += 40
        for (let f = 0; f < 2; f++) await frame()
        const now = rows()
        if (list.dataset.first !== first) return { before: had[had.indexOf(now[0]!) - 1]?.dataset.row, dropped: true, moved: 0 }
      }
    }, before)
  }
  const { before } = await down()
  const r = await down(before!)
  // once: what the page recorded on the way down.
  expect(r.dropped, 'the row that grew dropped the page above').toBe(true)
  // once: the same.
  expect(r.moved).toBeLessThan(2)
  // once: every error since the page was opened.
  expect(await page.evaluate(() => (window as unknown as { errors: string[] }).errors)).toEqual([])
})

/** A thread of 70 replies, its last ones cards that name an agent; its address. */
async function threadNamingAgents(d: Daemon) {
  const harbor = await project(d, 'harbor')
  const place = `project:${harbor.id}`
  const root = await say(d, place, 'Made-up root of a thread whose cards name an agent')
  for (let k = 1; k <= 70; k++) expect((await d.api.post('/api/chat/post', { place, root, text: `Made-up reply ${k}` })).status).toBe(200)
  // The service's own words on a delivery name who it was for.
  const q = new URLSearchParams({ place, root, limit: '20' })
  await expect.poll(async () => (await d.api.get<ChatPage>(`/api/chat?${q}`)).messages.filter(m => m.author.kind === 'system').length, { timeout: 30_000 }).toBeGreaterThan(3)
  return { harbor, address: `/p/${harbor.id}?thread=${root}` }
}
const agentsRead = (u: URL) => u.pathname === '/api/agents'

/** The reads `of` wait until they are let go; how many wait. */
async function held(page: Page, of: (u: URL) => boolean) {
  let waiting: (() => void)[] = []
  let open = false
  await page.route(of, async r => {
    if (!open) await new Promise<void>(ok => waiting.push(ok))
    await r.continue().catch(() => {}) // the test can be over
  })
  return {
    waiting: () => waiting.length,
    letGo: () => {
      open = true
      waiting.forEach(ok => ok())
      waiting = []
    },
  }
}

/** The list waits two seconds at most for names and Markdown: here until `giveUp`, whatever the machine's speed. */
async function patient(page: Page) {
  await page.addInitScript(() => {
    const later: (() => void)[] = []
    const set = window.setTimeout
    window.setTimeout = ((f: () => void, ms?: number, ...a: unknown[]) => (ms === 2000 ? -later.push(f) : set(f, ms, ...a))) as typeof set
    Object.assign(window, { giveUp: () => later.splice(0).forEach(f => f()) })
  })
  return { giveUp: () => page.evaluate(() => (window as unknown as { giveUp: () => void }).giveUp()) }
}

async function recordHeights(page: Page) {
  // Each frame from the first with rows: every height the title line, the view and each row had.
  await page.addInitScript(() => {
    const had: Record<string, number[]> = {}
    Object.assign(window, { had })
    const note = (k: string, e: Element) => {
      const h = Math.round(e.getBoundingClientRect().height * 100) / 100
      if (!(had[k] ??= []).includes(h)) had[k].push(h)
    }
    const frame = () => {
      const rows = document.querySelectorAll('[data-conversation-list] [data-row]')
      if (rows.length > 0) {
        note('title line', document.querySelector('[data-conversation-title]')!)
        note('view', document.querySelector('[data-conversation-list] [data-scroller]')!)
        for (const r of rows) note((r as HTMLElement).dataset.row!, r)
      }
      requestAnimationFrame(frame)
    }
    requestAnimationFrame(frame)
  })
}

async function expectStableHeights(page: Page, ...rows: string[]) {
  // once: what the page recorded since it was opened.
  const had = await page.evaluate(() => (window as unknown as { had: Record<string, number[]> }).had)
  expect(Object.keys(had)).toEqual(expect.arrayContaining(['title line', 'view', ...rows]))
  expect(Object.entries(had).filter(([, h]) => h.length > 1), 'what changed its height once drawn').toEqual([])
}

test('a_thread_is_drawn_once_its_agents_are_read_and_nothing_in_it_changes_height_after', async ({ page, d }) => {
  test.setTimeout(120_000)
  const { harbor, address } = await threadNamingAgents(d)
  await signedIn(page, d)
  await patient(page)
  const agents = await held(page, agentsRead)
  const title = await held(page, u => u.pathname === `/api/projects/${harbor.id}` || u.pathname === '/api/projects')
  await recordHeights(page)
  // The messages have come, the agents have not: nothing is drawn.
  const messages = page.waitForResponse(r => new URL(r.url()).pathname === '/api/chat')
  await page.goto(`${new URL(page.url()).origin}${address}`)
  await (await messages).finished()
  await expect.poll(agents.waiting).toBeGreaterThan(0)
  await settled(page)
  await expect(list(page)).toHaveCount(0)
  // The agents come: it is drawn, without its title, which comes last.
  agents.letGo()
  await expect(list(page).locator('[data-message]').last()).toBeInViewport()
  await expect(list(page).getByText('manager', { exact: true }).last()).toBeVisible()
  await expect(page.locator('[data-conversation-title] b')).not.toContainText(/\S/)
  title.letGo()
  await expect(page.locator('[data-conversation-title] b')).toContainText(/\S/)
  await settled(page)
  // once: a card the settled list shows.
  const card = await list(page).locator('[data-row]').filter({ hasText: 'did not get through to manager' }).last().getAttribute('data-row')
  await expectStableHeights(page, card!)
  await expect(list(page).locator('[data-message]').last()).toBeInViewport()
})

for (const how of ['does not answer', 'is refused'])
  test(`a_conversation_is_drawn_and_calls_no_agent_missing_when_the_read_of_its_agents ${how}`, async ({ page, d }) => {
    test.setTimeout(60_000)
    const { address } = await threadNamingAgents(d)
    await signedIn(page, d)
    const { giveUp } = await patient(page)
    if (how === 'is refused') await page.route(agentsRead, r => r.fulfill({ status: 500, json: {} }))
    else await held(page, agentsRead)
    const messages = page.waitForResponse(r => new URL(r.url()).pathname === '/api/chat')
    await page.goto(`${new URL(page.url()).origin}${address}`)
    await (await messages).finished()
    if (how === 'does not answer') {
      await settled(page)
      await expect(list(page)).toHaveCount(0)
      await giveUp()
    }
    await expect(list(page).locator('[data-message]').last()).toBeInViewport({ timeout: 15_000 })
    await expect(list(page).locator('[data-chip="not_here"]')).toHaveCount(0, { timeout: 5_000 })
    await expect(list(page).locator('[data-chip="not_read"]').last()).toBeVisible({ timeout: 5_000 })
  })

test('a_conversation_opened_again_waits_for_nothing_it_has_read', async ({ page, d }) => {
  const { harbor, address } = await threadNamingAgents(d)
  await signedIn(page, d)
  await patient(page)
  await page.goto(`${new URL(page.url()).origin}${address}`)
  const newest = list(page).locator('[data-message]').last()
  await expect(newest).toBeInViewport()
  const title = page.locator('[data-conversation-title] b')
  await expect(title).toContainText(/\S/)
  const named = (await title.textContent())!
  // To "needs you" and back: its title is asked for again and does not come.
  const again = await held(page, u => u.pathname === `/api/projects/${harbor.id}`)
  await page.getByRole('tab', { name: 'Needs you' }).click()
  await expect(list(page)).toHaveCount(0)
  await page.getByRole('tab', { name: 'Conversation' }).click()
  await expect.poll(again.waiting).toBeGreaterThan(0)
  await expect(newest).toBeInViewport()
  await expect(title).toHaveText(named)
})

fixedTest('a_thread_opens_at_the_end_of_a_table_drawn_late_and_follows_the_next_reply', async ({ page, d }) => {
  // Keep the manager stopped so nothing else follows the table while the thread opens.
  const harbor = await project(d, 'harbor')
  const place = `project:${harbor.id}`
  const root = await say(d, place, 'Made-up root of a long thread')
  const reply = async (text: string) => (await d.api.post<{ message: { id: string } }>('/api/chat/post', { place, root, text })).body.message.id
  // The earlier lists shrink when formatted, while the table grows.
  const messages = [root]
  for (let k = 1; k <= 32; k++) messages.push(await reply(`**Report ${k}**\n\n- read the files\n- ran the tests\n\nDone.`))
  const rows = Array.from({ length: 12 }, (_, i) => `| file-${i + 1}.ts | 12 of 13 | 13 of 13 |`)
  const report = await reply(['## Results', '', '| File | Before | After |', '|---|---|---|', ...rows].join('\n'))
  await signedIn(page, d)
  await patient(page)
  await recordHeights(page)
  let delayed = false
  await page.route(u => u.pathname.startsWith('/assets/Markdown'), async r => {
    delayed = true
    await new Promise(ok => setTimeout(ok, 300))
    await r.continue()
  })
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}?thread=${root}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await expect(list(page)).toHaveAttribute('data-last', report)
  // The top of the message can still be in view when its table has grown below the bottom.
  const end = list(page).locator(`[data-message="${report}"] tbody tr:last-child`)
  await expect(end).toContainText('file-12.ts')
  expect(delayed).toBe(true)
  await settled(page)
  await expectStableHeights(page, ...messages, report)
  await expect(end).toBeInViewport({ ratio: 1 })
  const next = await reply('Made-up reply after opening')
  await expect(list(page).locator(`[data-message="${next}"]`)).toBeInViewport({ ratio: 1 })
})

// The manager stays stopped: no answer of its own comes beside the replies.
fixedTest('a_thread_opens_at_its_newest_follows_it_keeps_a_reader_who_went_up_and_lands_on_a_jump', async ({ page, d }) => {
  test.setTimeout(120_000)
  const harbor = await project(d, 'harbor')
  const place = `project:${harbor.id}`
  const root = await say(d, place, 'Made-up root of a long thread')
  // More replies than a page: the thread pages up too.
  const replies: string[] = []
  for (let k = 1; k <= 70; k++) {
    const r = await d.api.post<{ message: { id: string } }>(`/api/chat/post`, { place, root, text: `Made-up reply ${k}` })
    expect(r.status).toBe(200)
    replies.push(r.body.message.id)
  }
  await signedIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}?thread=${root}`)
  await expect(page.locator('[data-back]')).toBeVisible()
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  const scroller = list(page).locator('[data-scroller]')
  const gap = () => scroller.evaluate(e => e.scrollHeight - e.clientHeight - e.scrollTop)
  // Opened at its newest.
  await expect(list(page).locator('[data-message]').last()).toBeInViewport()
  await expect.poll(gap).toBeLessThanOrEqual(2)
  // A new reply at the bottom is followed.
  const next = (await d.api.post<{ message: { id: string } }>(`/api/chat/post`, { place, root, text: 'Made-up reply at the bottom' })).body.message.id
  await expect(page.locator(`[data-message="${next}"]`)).toBeInViewport()
  await settled(page)
  // The reader goes up until an older page is asked for, held until the row the reader looks at
  // is noted: once it has come above, that row is in view, and a new reply does not move it.
  let release!: () => void
  const held = new Promise<void>(ok => (release = ok))
  let asked = false
  await page.route('**/api/chat?*before=*', async r => {
    asked = true
    await held
    await r.continue()
  })
  const first = await list(page).getAttribute('data-first')
  await wheelUntil(page, -600, () => asked)
  const kept = await looked(page)
  release()
  await expect(list(page)).not.toHaveAttribute('data-first', first!)
  await settled(page)
  await expect(page.locator(`[data-message="${kept}"]`)).toBeInViewport()
  // The list still reaches the newest, which the reader saw, and keeps one page below the view's: a
  // reply is read, and dropped with its page at once. No notice follows it; "to the newest" says that it came.
  await expect(list(page)).toHaveAttribute('data-last', next)
  await expect(list(page)).toHaveAttribute('data-end', '')
  expect((await d.api.post(`/api/chat/post`, { place, root, text: 'Made-up reply while the reader is up' })).status).toBe(200)
  await expect(list(page).locator('[data-to-newest]')).toHaveAttribute('data-heard', '')
  await expect(list(page)).toHaveAttribute('data-last', next)
  await settled(page)
  await expect(page.locator(`[data-message="${kept}"]`)).toBeInViewport()
  // A jump to a message the list holds, out of view below: the last it holds.
  const near = (await list(page).locator('[data-message]').last().getAttribute('data-message'))!
  await expect(page.locator(`[data-message="${near}"]`)).toBeAttached()
  await expect(page.locator(`[data-message="${near}"]`)).not.toBeInViewport()
  await jumpInside(page, near)
  // Opened anew at its newest, a jump to a reply it does not hold.
  await page.unroute('**/api/chat?*before=*')
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}?thread=${root}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  const far = replies[10]!
  await expect(page.locator(`[data-message="${far}"]`)).toHaveCount(0)
  await jumpInside(page, far)
})

for (const scheme of ['light', 'dark'] as const)
test(`topics_are_blocks_on_the_ground_of_a_channel_${scheme}`, async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  const intent = harbor.intents.find(i => i.state === 'delegated')!
  const place = `intent:${intent.id}`
  const wide = `${'unbroken'.repeat(20)} and a table.\n\n| a | b |\n| - | - |\n| ${'cell '.repeat(30)} | ${'w'.repeat(80)} |\n\n\`\`\`\n${'make '.repeat(60)}\n\`\`\``
  const ids: string[] = []
  for (const text of ['The parser keeps each row once. It reads them back.', `A first line here. ${wide}`]) ids.push(await say(d, place, text))
  await page.emulateMedia({ colorScheme: scheme })
  await signedIn(page, d)
  await page.evaluate(() => localStorage.setItem('workriver.next.right', '340'))
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${intent.id}?view=flow`)
  const [one, two] = ids.map(id => page.locator(`[data-message="${id}"]`)) as [Locator, Locator]
  await expect(two.locator('.md-first')).toHaveText('A first line here.')
  await settled(page)
  const css = (e: Locator, of: string) => e.evaluate((x, of) => getComputedStyle(x).getPropertyValue(of), of)
  const ground = list(page).locator('xpath=ancestor::*[contains(@class, "talk-ground")]')
  const clear = 'rgba(0, 0, 0, 0)'
  for (const block of [one, two]) {
    await expect(block).toHaveCSS('border-radius', '10px')
    await expect(block).toHaveCSS('padding', '12px 14px')
    await expect.poll(async () => [clear, await css(ground, 'background-color')].includes(await css(block, 'background-color')), 'its own colour').toBe(false)
  }
  // The heading over who and when, and 12 px to the next row of a block.
  await expect.poll(async () => (await one.locator('.md-first').boundingBox())!.y < (await one.locator('time').boundingBox())!.y).toBe(true)
  await expect(one.locator('.md-first')).toHaveCSS('font-weight', '650')
  await expect(one.locator('xpath=..')).toHaveCSS('padding', '0px')
  await expect(one).toHaveCSS('margin', '6px 12px')
  // A folded run and workriver's own line lie on the ground.
  await expect(list(page).locator('[data-folded]').first()).toHaveCSS('background-color', clear)
  await expect(list(page).locator('[data-message][data-author="system"]:not([data-talk-block])').first()).toHaveCSS('background-color', clear)
  // What is wide scrolls in its own box.
  const over = () => list(page).evaluate(e => [e.querySelector('[data-scroller]')!, ...e.querySelectorAll('[data-message]')].filter(x => x.scrollWidth > x.clientWidth).map(x => x.outerHTML.slice(0, 200)))
  await expect.poll(over).toEqual([])
  // Its thread: no block, the heading stays.
  await one.locator('[data-reply]').click()
  await expect(page.locator('[data-back]')).toBeVisible()
  await expect(one.locator('.md-first')).toHaveText('The parser keeps each row once.')
  await expect(one).toHaveCSS('background-color', clear)
  await expect(page.locator('.talk-ground, [data-talk-block]')).toHaveCount(0)
})

test.describe('the line one reads at', () => {
  const inI1 = `from message m where m.intent_id = (select i.id from intent i where i.project_id = (select id from project where title = 'harbor') and i.no = 1) and m.thread_root is null and m.void_at is null`
  // Every second message of harbor's first intent has a picture.
  test.use({
    seeded: {
      profile: 'small',
      options: {
        edit: `insert into attachment select lower(hex(randomblob(4))) || '-0000-7000-8000-' || lower(hex(randomblob(6))), a.created_at, a.owner, x.id, 0, a.sha256, a.name, a.mime, a.size
          from (select m.id ${inI1} and m.pos % 2 = 0 and not exists (select 1 from attachment where owner_id = m.id)) x, (select * from attachment where owner = 'message' and mime = 'image/svg+xml' limit 1) a;`,
      },
    },
  })

  /**
   * The first line of text whole in view, of `message` when it is given: whose it is, its first
   * sign's place in the text, and where it stands; how many pictures are in view. With `at`, that
   * line: the row may stand still while what is in it moves.
   */
  const reading = (page: Page, message?: string, at?: number) =>
    list(page).locator('[data-scroller]').evaluate((s, [message, at]) => {
      const v = s.getBoundingClientRect()
      const pictures = [...s.querySelectorAll('[data-message] img')].map(i => i.getBoundingClientRect()).filter(b => b.height > 0 && b.bottom > v.top && b.top < v.bottom).length
      for (const text of s.querySelectorAll(`[data-message${message ? `="${message}"` : ''}] .md`)) {
        const row = text.closest<HTMLElement>('[data-message]')!
        if (row.getBoundingClientRect().bottom < v.top) continue
        const nodes = document.createTreeWalker(text, NodeFilter.SHOW_TEXT)
        for (let before = 0, n = nodes.nextNode() as Text | null; n; before += n.length, n = nodes.nextNode() as Text | null)
          for (let k = at === undefined ? 0 : Math.max(0, at - before); k < n.length; k++) {
            const sign = document.createRange()
            sign.setStart(n, k)
            sign.setEnd(n, k + 1)
            const { top, height } = sign.getBoundingClientRect()
            if (at !== undefined || (height > 0 && top >= v.top)) return { id: row.dataset.message!, at: before + k, y: top - v.top, pictures }
          }
      }
      throw new Error('no line of text is in view')
    }, [message, at] as const)

  async function stays(page: Page, was: Awaited<ReturnType<typeof reading>>) {
    expect(was.pictures, 'a picture is in view').toBeGreaterThan(0)
    await settled(page)
    await expect.poll(async () => Math.abs((await reading(page, was.id, was.at)).y - was.y)).toBeLessThanOrEqual(1)
  }

  test('stays_where_it_is_while_topics_are_drawn_again_come_above_are_unfolded_and_after_a_jump', async ({ page, d }) => {
    test.setTimeout(120_000)
    const harbor = await project(d, 'harbor')
    const ended = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/projects/${harbor.id}/intents?state=ended`)
    const i1 = ended.items.find(i => i.no === 1)!
    const messages = (await whole(d, `intent:${i1.id}`)) as (Message & { long: boolean; kind: string })[]
    await signedInWithAllMessages(page, d)
    let release!: () => void
    const held = new Promise<void>(ok => (release = ok))
    let asked = false
    await page.route(u => u.pathname === '/api/chat', async r => {
      if (r.request().url().includes('before=')) {
        asked = true
        await held
      }
      await r.continue()
    })
    // What the rows drawn are read again from.
    await page.route(u => u.pathname === '/api/messages', r => rewrite(r, (b: { items: { replies: number | null }[] }) => b.items.forEach(m => (m.replies = 7))))
    await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${i1.id}`)
    await expect(list(page)).toHaveAttribute('data-count', '50')
    await settled(page)

    // An older page comes above.
    await wheelUntil(page, -600, () => asked)
    let was = await reading(page)
    release()
    await expect.poll(() => count(page)).toBeGreaterThan(50)
    await stays(page, was)

    // Every topic is drawn again: each has replies now.
    was = await reading(page)
    await say(d, `project:${harbor.id}`, 'A notice of a message')
    await expect(page.locator(`[data-message="${was.id}"] [data-reply]`)).toHaveText('7 replies')
    await stays(page, was)

    // A long one jumped to, far up, then unfolded.
    const long = messages.findLast((m, k) => m.long && m.kind === 'text' && k > 60 && k < messages.length - 120)!
    await jumpTo(page, `/p/${harbor.id}/i/${i1.id}`, long)
    was = await reading(page, long.id)
    await stays(page, was)
    await page.locator(`[data-message="${long.id}"] [data-show-all]`).click()
    await expect(page.locator(`[data-message="${long.id}"] [data-show-all]`)).toHaveCount(0)
    await stays(page, was)
    await page.unrouteAll({ behavior: 'ignoreErrors' })
  })
})

test('references_stay_in_their_sentence_in_the_narrowest_column', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  const intent = harbor.intents.find(i => i.state === 'delegated')!
  const { items } = await d.api.get<{ items: { id: string; no: number; title: string }[] }>(`/api/intents/${intent.id}/tasks`)
  const named = items.sort((a, b) => b.title.length - a.title.length).slice(0, 3)
  const lead = (await d.api.get<{ items: { id: string; name: string; intent: string | null }[] }>(`/api/agents?project=${harbor.id}&state=live`)).items.find(a => a.intent === intent.id)!
  const [one, two, three] = named.map(t => `<#task:${t.id}>`)
  const id = await say(d, `intent:${intent.id}`, `First ${one} goes before ${two}, and ${three} waits for both. Ask <@agent:${lead.id}> or <@human>, or run \`workriver task show ${named[0]!.id}\`.`)
  await signedIn(page, d)
  await page.evaluate(() => localStorage.setItem('workriver.next.right', '340'))
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${intent.id}#m-${id}`)
  const row = page.locator(`[data-message="${id}"]`)
  const chips = row.locator('[data-chip="task"]')
  await expect(chips).toHaveCount(3)
  await settled(page)
  // What breaks the rule: a chip of more than one line, a title wider than 12 em, and what is wider than the column.
  const faults = () => row.evaluate(e => {
    const box = (x: Element) => x.getBoundingClientRect()
    const px = (x: Element, of: 'fontSize' | 'lineHeight') => parseFloat(getComputedStyle(x)[of])
    const scroller = e.closest('[data-scroller]')!
    return [
      ...[...e.querySelectorAll('[data-chip="task"]')].filter(c => box(c).height > 1.5 * px(c, 'lineHeight') || box(c.children[1]!).width > 12.01 * px(c, 'fontSize')),
      ...[...e.querySelectorAll('*')].filter(x => box(x).right > box(e).right + 0.5),
      ...(scroller.scrollWidth > scroller.clientWidth ? [scroller] : []),
    ].map(x => x.outerHTML.slice(0, 200))
  })
  await expect.poll(faults).toEqual([])
  await expect(row.locator('.md p:has([data-chip="task"])'), 'the sentence is one paragraph').toHaveCount(1)
  const tip = page.locator('[role="tooltip"]')
  const whole = `i${intent.no}#${named[0]!.no} ${named[0]!.title}`
  await chips.first().hover()
  await expect(tip).toHaveText(whole)
  await page.mouse.move(0, 0, { steps: 5 })
  await expect(tip).toHaveCount(0)
  await chips.first().focus()
  await expect(tip).toHaveText(whole)
  await expect(row.locator('[data-chip="agent"]')).toContainText(lead.name)
  await expect(row.locator('[data-chip="human"]')).toHaveText('You')
  const inCode = row.locator('code .id-hint')
  await expect(inCode).toHaveText(named[0]!.id)
  await inCode.focus()
  await expect(tip).toHaveText(whole)
  await chips.first().focus()
  await inCode.hover()
  await expect(tip).toHaveText(whole)
})

test.describe('a long message', () => {
  // A message of harbor's first intent a few rows above its newest, made over 4 KB: its list
  // shows its beginning and "show all".
  const lines = Array.from({ length: 400 }, (_, k) => `line ${k + 1} of a long message`).join('\n')
  test.use({
    seeded: {
      profile: 'small',
      options: {
        edit: `update message set text = '${lines}' where id = (select m.id from message m where m.intent_id = (select i.id from intent i where i.project_id = (select id from project where title = 'harbor') and i.no = 1) and m.thread_root is null and m.void_at is null order by m.pos desc limit 1 offset 3);`,
      },
    },
  })

  test('show_all_stays_open_when_its_row_is_read_again', async ({ page, d }) => {
    test.setTimeout(120_000)
    const harbor = await project(d, 'harbor')
    const ended = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/projects/${harbor.id}/intents?state=ended`)
    const i1 = ended.items.find(i => i.no === 1)!
    const messages = await whole(d, `intent:${i1.id}`)
    const long = messages[messages.length - 4]!.id
    await signedInWithAllMessages(page, d)
    await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${i1.id}`)
    await expect(list(page)).toHaveAttribute('data-end', '')
    await settled(page)
    const fulls: string[] = []
    page.on('request', r => r.url().includes(`/api/messages/${long}`) && fulls.push(r.url()))
    await page.locator(`[data-message="${long}"] [data-show-all]`).click()
    await expect(page.locator(`[data-message="${long}"] [data-text]`)).toContainText('line 400 of a long message')
    // Let the first older page come only once a turn has ended at the local top. The
    // reader must scroll on after it comes: the long message is still held one page below.
    let release!: () => void
    const held = new Promise<void>(ok => (release = ok))
    await page.route('**/api/chat?*before=*', async r => {
      await held
      await r.continue()
    }, { times: 1 })
    const scroller = list(page).locator('[data-scroller]')
    await wheelUntil(page, -2000, async () => {
      if (await scroller.evaluate(e => e.scrollTop <= 0)) release()
      return (await page.locator(`[data-message="${long}"]`).count()) === 0
    }, messages[0]!.id)
    await wheelUntil(page, 2000, async () => (await page.locator(`[data-message="${long}"]`).count()) === 1)
    // Read again with its page, it is shown whole, as it was: not read whole a second time.
    await expect(page.locator(`[data-message="${long}"] [data-text]`)).toContainText('line 400 of a long message')
    await expect(page.locator(`[data-message="${long}"] [data-show-all]`)).toHaveCount(0)
    expect(fulls).toHaveLength(1)
  })

  test('show_all_stays_open_across_a_jump_inside_the_conversation', async ({ page, d }) => {
    const harbor = await project(d, 'harbor')
    const ended = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/projects/${harbor.id}/intents?state=ended`)
    const i1 = ended.items.find(i => i.no === 1)!
    const messages = await whole(d, `intent:${i1.id}`)
    const long = messages[messages.length - 4]!.id
    const other = messages[messages.length - 12]!.id
    await signedInWithAllMessages(page, d)
    await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${i1.id}`)
    await expect(list(page)).toHaveAttribute('data-end', '')
    await settled(page)
    const fulls: string[] = []
    page.on('request', r => r.url().includes(`/api/messages/${long}`) && fulls.push(r.url()))
    await page.locator(`[data-message="${long}"] [data-show-all]`).click()
    await expect(page.locator(`[data-message="${long}"] [data-text]`)).toContainText('line 400 of a long message')
    // A jump to another message of the same channel, inside the page (as a link of the page
    // goes): the list is drawn anew around it, and the long message is drawn as it was left.
    await page.evaluate(id => {
      window.history.pushState(null, '', `${location.pathname}#m-${id}`)
      window.dispatchEvent(new Event('workriver:address'))
    }, other)
    await expect(page.locator(`[data-message="${other}"]`)).toHaveAttribute('data-at', '')
    await expect(page.locator(`[data-message="${long}"] [data-text]`)).toContainText('line 400 of a long message')
    await expect(page.locator(`[data-message="${long}"] [data-show-all]`)).toHaveCount(0)
    expect(fulls).toHaveLength(1)
  })
})
