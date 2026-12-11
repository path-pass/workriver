// The long channel (page.md 21.7, P2a): a jump lands on its message wherever it is in the
// conversation, and a tab hidden while more than three pages came catches up to the newest
// when shown again (rule 4: page after page, until a page has no `newer`).
import type { Page, Request } from '@playwright/test'
import { project, signIn, type Daemon } from './daemon'
import { atFirstMeasured, expect, placeOf, positioned, settled, test } from './fixtures'

interface Message {
  id: string
  author: { kind: string }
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
  const scroller = list(page).locator('[data-scroller]')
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

/**
 * The most messages a list holds of its own (the user's not written yet aside): the pages the view
 * meets, at most two of 50 for a view shorter than a page, and one more each side.
 */
const BOUND = 200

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
  await wheelUntil(page, -2000, async () => where(await list(page).getAttribute('data-first')) < top)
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
  // Once every row has come and the list has put itself in place: the message whole in view, at
  // the view's middle (rows put above move it in the rows' box, and the view by as much).
  await settled(page)
  await positioned(page, '[data-conversation-list]', at)
  const p = await placeOf(page, '[data-conversation-list]', at)
  expect(p.above).toBeGreaterThanOrEqual(-0.5)
  expect(p.below).toBeGreaterThanOrEqual(-0.5)
  expect(Math.abs(p.middle)).toBeLessThanOrEqual(1)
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
  // Shown again: the newest drawn at the bottom, in view.
  await expect(list(page)).toHaveAttribute('data-last', cards[cards.length - 1]!, { timeout: 30_000 })
  await expect(page.locator(`[data-message="${cards[cards.length - 1]}"]`)).toBeInViewport()
  await settled(page)
  // Page after page from where it stood, each once: three of 50, then the rest.
  const after = reads.filter(u => new URL(u).searchParams.has('after')).map(u => new URL(u).searchParams.get('after'))
  expect(after.length, 'page after page').toBeGreaterThanOrEqual(4)
  expect(new Set(after).size, 'no page read twice').toBe(after.length)
  // What it holds is the channel's newest messages, one run, each once, and no more than the pages
  // the view meets and one more (pages far above it were dropped on the way).
  const held = await list(page).locator('[data-message]').evaluateAll(rows => rows.map(r => (r as HTMLElement).dataset.message!))
  const all = (await whole(d, `project:${harbor.id}`)).map(m => m.id)
  expect(held).toEqual(all.slice(all.length - held.length))
  expect(held.length).toBeLessThan(before + 151)
  expect(held.length).toBeLessThanOrEqual(BOUND)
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

/**
 * From now on, in every frame of the list in `page`: how many messages are in it twice, how many
 * are hidden, how far the row at the top of the view now has moved from where it is now, and the
 * height of the row `watch` when it is there. Ended by `stop`.
 */
async function everyFrame(page: Page, watch?: string) {
  await list(page).locator('[data-scroller]').evaluate((s, watch) => {
    const w = window as unknown as { frames: { twice: number; hidden: number; moved: number; height?: number }[]; stop?: boolean }
    w.frames = []
    w.stop = false
    const box = () => s.getBoundingClientRect().top
    const first = [...s.querySelectorAll<HTMLElement>('[data-row]')].find(x => x.getBoundingClientRect().bottom > box())!
    const kept = { id: first.dataset.row!, at: first.getBoundingClientRect().top - box() }
    const frame = () => {
      const rows = [...s.querySelectorAll<HTMLElement>('[data-message]')]
      const ids = rows.map(r => r.dataset.message!)
      const row = s.querySelector<HTMLElement>(`[data-row="${kept.id}"]`)
      w.frames.push({
        twice: ids.length - new Set(ids).size,
        hidden: rows.filter(r => r.closest('[aria-hidden="true"]') !== null || getComputedStyle(r).visibility === 'hidden').length,
        moved: row ? Math.abs(row.getBoundingClientRect().top - box() - kept.at) : Infinity,
        height: watch ? s.querySelector(`[data-row="${watch}"]`)?.getBoundingClientRect().height : undefined,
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
  }, watch)
}

/** Ten more frames, then the frames `everyFrame` saw (each as it was painted). */
async function framesSeen(page: Page) {
  return page.evaluate(async () => {
    for (let f = 0; f < 10; f++) await new Promise(ok => requestAnimationFrame(ok))
    const w = window as unknown as { frames: { twice: number; hidden: number; moved: number; height?: number }[]; stop: boolean }
    w.stop = true
    return w.frames
  })
}

test('a_page_put_above_is_drawn_once_where_it_stays_and_moves_nothing', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  const ended = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/projects/${harbor.id}/intents?state=ended`)
  const i1 = ended.items.find(i => i.no === 1)!
  await signedIn(page, d)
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
  await everyFrame(page)
  release()
  await expect(list(page)).toHaveAttribute('data-count', '100')
  // In every frame: each message drawn once, in the list, never hidden; the row at the top of the
  // view where it was.
  const frames = await framesSeen(page)
  expect(frames.filter(f => f.twice > 0 || f.hidden > 0 || f.moved > 1)).toEqual([])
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
  const scroller = list(page).locator('[data-scroller]')
  // The reader turns the wheel up until the older page is asked for.
  await wheelUntil(page, -2000, () => asked)
  // Nearest the view first; those drawn as their one paragraph (a sentence, not a system line's
  // smaller text nor a note in Markdown's lines), as the model row below is.
  const coming = (await read).filter(m => m.author.kind !== 'system' && !m.text.includes('\n')).reverse()
  // A width with a fraction at which one of the rows coming breaks a line otherwise than at that
  // width rounded (as a box given a copied clientWidth would), the list set to it, and that
  // row's sizes watched.
  const chosen = await scroller.evaluate((s, coming) => {
    const rows = s.querySelector<HTMLElement>('[data-rows]')!
    const outer = s.closest<HTMLElement>('[data-conversation-list]')!
    const probe = document.createElement('div')
    probe.style.cssText = 'position:absolute;visibility:hidden;left:0;top:0'
    outer.append(probe)
    // A row drawn as one paragraph: which rows are drawn first depends on how far the wheel went.
    const like = [...s.querySelectorAll<HTMLElement>('[data-message]')].find(r => r.dataset.author !== 'system' && r.querySelector('[data-text] p:only-child'))
    if (!like) throw new Error('no row drawn as one paragraph to measure the rows coming by')
    // The whole row, as the frames below measure it.
    const model = like.closest<HTMLElement>('[data-row]')!.cloneNode(true) as HTMLElement
    probe.append(model)
    const high = (text: string, w: number) => {
      probe.style.width = `${w}px`
      model.querySelector('p')!.textContent = text
      return model.getBoundingClientRect().height
    }
    const full = rows.getBoundingClientRect().width
    // With the height it has drawn at that width, here, before the list draws it.
    let found: { id: string; w: number; drawn: number } | undefined
    for (let x = Math.floor(full) - 1; x > full - 120 && !found; x--) {
      for (const m of coming) {
        const f = [0.25, 0.75].find(f => high(m.text, x + f) !== high(m.text, Math.round(x + f)))
        if (f !== undefined) {
          found = { id: m.id, w: x + f, drawn: high(m.text, x + f) }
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
    return { ...found, width: rows.getBoundingClientRect().width }
  }, coming)
  expect(chosen, 'a width at a line break of a row coming').toBeDefined()
  expect(chosen!.width).toBeCloseTo(chosen!.w, 2)
  // The page is let go: its rows come in at that width, the reader still.
  await everyFrame(page, chosen!.id)
  release()
  await expect(list(page)).toHaveAttribute('data-count', '100')
  const frames = await framesSeen(page)
  // In every frame the row at the top of the view stays where it was, and the chosen row, from
  // the frame it is first drawn in, has the height measured for it at that width: the one it is
  // drawn at, never corrected.
  expect(frames.filter(f => f.moved > 1)).toEqual([])
  const heights = frames.flatMap(f => (f.height === undefined ? [] : [f.height]))
  expect(heights.length).toBeGreaterThan(0)
  expect([...new Set(heights)]).toEqual([chosen!.drawn])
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

test('a_list_opened_at_its_bottom_is_never_short_of_it_once_it_has_been_there', async ({ page, d }) => {
  // Each frame from the page's start, once the list's rows are taller than its view: how far the
  // view is from the list's bottom. Nobody moves it: no reader input in this test.
  await page.addInitScript(() => {
    const w = window as unknown as { gaps: [number, boolean][] }
    w.gaps = []
    const frame = () => {
      const s = document.querySelector<HTMLElement>('[data-conversation-list] [data-scroller]')
      const rows = s?.querySelector<HTMLElement>('[data-rows]')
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
  // Rows that grow while it puts itself there (Markdown drawn late) move nothing it shows: once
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
  const scroller = list(page).locator('[data-scroller]')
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
  // In the first frame the list has rows: whether the message the address names is whole in view.
  await page.addInitScript(() => {
    const frame = () => {
      const s = document.querySelector<HTMLElement>('[data-conversation-list] [data-scroller]')
      if (s?.querySelector('[data-row]')) {
        const r = s.querySelector(`[data-message="${location.hash.slice(3)}"]`)?.getBoundingClientRect()
        const v = s.getBoundingClientRect()
        ;(window as unknown as { first: boolean }).first = r !== undefined && r.top >= v.top - 0.5 && r.bottom <= v.bottom + 0.5
        return
      }
      requestAnimationFrame(frame)
    }
    requestAnimationFrame(frame)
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
  // The list is first drawn with the message in view, not at its top: so no page above is asked
  // for, and the view does not move under the jump.
  expect(await page.evaluate(() => (window as unknown as { first?: boolean }).first)).toBe(true)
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
  const scroller = list(page).locator('[data-scroller]')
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
  const scroller = list(page).locator('[data-scroller]')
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

test('a_long_read_holds_a_bounded_number_of_rows_and_reads_them_again_on_the_way_back', async ({ page, d }) => {
  test.setTimeout(180_000)
  // harbor's first intent, ended: some 430 messages, nine pages.
  const harbor = await project(d, 'harbor')
  const ended = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/projects/${harbor.id}/intents?state=ended`)
  const i1 = ended.items.find(i => i.no === 1)!
  const messages = await whole(d, `intent:${i1.id}`)
  await signedIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${i1.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  await countEveryFrame(page)
  const reads: URL[] = []
  page.on('request', r => r.url().includes('/api/chat?') && reads.push(new URL(r.url())))
  // Up to the oldest: the pages below the view are dropped on the way, the list no longer
  // reaches the newest.
  await wheelUntil(page, -2000, async () => (await list(page).getAttribute('data-first')) === messages[0]!.id)
  await expect(list(page)).not.toHaveAttribute('data-end', '')
  // Back down to the newest: the pages dropped are read again, from the positions kept.
  await wheelUntil(page, 2000, async () => (await list(page).getAttribute('data-end')) === '' && (await list(page).getAttribute('data-last')) === messages[messages.length - 1]!.id)
  expect(reads.filter(u => u.searchParams.has('after')).length, 'pages read again on the way back').toBeGreaterThanOrEqual(5)
  // Each read once on the way: no position read twice either way.
  for (const way of ['before', 'after']) {
    const at = reads.filter(u => u.searchParams.has(way)).map(u => u.searchParams.get(way))
    expect(new Set(at).size, `no ${way} read twice`).toBe(at.length)
  }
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
  // The reader goes down 40 px at a time (the wheel's turn told first, as a reader's comes). In
  // the two frames after each step the row at the view's middle has moved up by those 40 px and
  // no more: rows dropped above it, or put below, move nothing in view.
  const r = await list(page).locator('[data-scroller]').evaluate(async s => {
    const frame = () => new Promise(ok => requestAnimationFrame(ok))
    const list = s.closest<HTMLElement>('[data-conversation-list]')!
    s.dispatchEvent(new WheelEvent('wheel', { deltaY: 1 }))
    let worst = 0
    let drops = 0
    for (let step = 0; step < 1500 && drops < 3; step++) {
      if (s.scrollHeight - s.clientHeight - s.scrollTop < 41) {
        if (list.dataset.end === '') break
        await frame()
        continue
      }
      const v = s.getBoundingClientRect()
      const middle = document.elementFromPoint(v.left + v.width / 2, v.top + v.height / 2)!.closest<HTMLElement>('[data-row]')!
      const top = middle.getBoundingClientRect().top
      const was = list.dataset.first
      s.scrollTop += 40
      for (let f = 0; f < 2; f++) {
        await frame()
        worst = Math.max(worst, middle.isConnected ? Math.abs(middle.getBoundingClientRect().top - (top - 40)) : Infinity)
      }
      if (list.dataset.first !== was) drops++
    }
    return { worst, drops }
  })
  expect(await list(page).getAttribute('data-first')).not.toBe(first)
  expect(r.drops, 'pages dropped above on the way down').toBeGreaterThan(0)
  expect(r.worst).toBeLessThanOrEqual(1)
  expect(await count(page)).toBeLessThanOrEqual(BOUND)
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
  expect(await gap(), 'followed while held').toBeLessThanOrEqual(2)
  // Released away from the control, so nothing is clicked: the next message is followed too.
  await page.mouse.move(b.x + b.width / 2, 5)
  await page.mouse.up()
  await drawn(page, await say(d, place, 'Made-up message after it was released'))
  await settled(page)
  expect(await gap(), 'followed after').toBeLessThanOrEqual(2)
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
  const k = await controls.evaluateAll((bs, top) => bs.findLastIndex(b => b.getBoundingClientRect().height > 0 && b.getBoundingClientRect().bottom < top), top)
  expect(k, 'a control above the view').toBeGreaterThanOrEqual(0)
  const control = controls.nth(k)
  await control.focus()
  await expect(control).toBeInViewport()
  await drawn(page, await say(d, `project:${harbor.id}`, 'Made-up message after a control was focused'))
  await settled(page)
  await expect(control).toBeInViewport()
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
  await page.locator('[data-box]').press('Enter')
  const drawn = await list(page).locator('[data-row^="draft:"]').elementHandle()
  expect(drawn, 'the row drawn from the draft').not.toBeNull()
  release()
  // The message written, as the service answered the post (others may come after it: the
  // service's own word that it did not reach the manager, for one).
  const written = ((await (await posted).json()) as { message: { id: string } }).message.id
  // Once written, the message's row is the same element: the reader's row held across the
  // change is not lost with it.
  await expect.poll(async () => (await drawn!.getAttribute('data-row'))?.startsWith('draft:'), { timeout: 15_000 }).toBe(false)
  expect(await drawn!.evaluate(r => r.isConnected)).toBe(true)
  expect(await drawn!.getAttribute('data-row')).toBe(written)
})

test('a_list_gone_far_up_goes_back_to_the_newest', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  const ended = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/projects/${harbor.id}/intents?state=ended`)
  const i1 = ended.items.find(i => i.no === 1)!
  const all = await whole(d, `intent:${i1.id}`)
  await signedIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${i1.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  // Up to the oldest: the newest pages are dropped on the way.
  await wheelUntil(page, -2000, async () => (await list(page).getAttribute('data-first')) === all[0]!.id)
  await settled(page)
  await expect(list(page)).not.toHaveAttribute('data-end', '')
  // To the newest: read anew from the newest, at its bottom.
  await list(page).locator('[data-to-newest]').click()
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  await expect(page.locator(`[data-message="${all[all.length - 1]!.id}"]`)).toBeInViewport()
  await expect(list(page).locator('[data-to-newest]')).toHaveCount(0)
})

test('a_list_away_from_the_newest_goes_back_to_it_and_a_message_sent_there_is_drawn_there', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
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
  await page.locator('[data-box]').press('Enter')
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
  await page.locator('[data-box]').press('Enter')
  await expect(list(page).locator('[data-row^="draft:"]')).toHaveCount(1)
  // Up to the oldest: each page above is read, the draft's row notwithstanding.
  await wheelUntil(page, -2000, async () => (await list(page).getAttribute('data-first')) === all[0]!.id)
  release()
})

test('a_list_at_rest_asks_nothing_after_messages_came_one_at_a_time', async ({ page, d }) => {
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
  const answers = async () => (await whole(d, place)).filter(m => m.author.kind === 'system').length
  const had = await answers()
  for (let k = 1; k <= 160; k++) {
    const posted = await d.api.post(`/api/chat/post`, { place, text: `Line ${k}` })
    expect(posted.status).toBe(200)
  }
  await expect.poll(answers, { timeout: 60_000 }).toBeGreaterThanOrEqual(had + 160)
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
  const view = await scroller.evaluate(s => s.clientHeight)
  expect(view, 'the view is taller than 50 rows').toBeGreaterThan(fifty)
  // Up a third of a view at a time: at each place the list comes to rest, then asks nothing.
  await scroller.hover()
  for (let k = 0; k < 12; k++) {
    await page.mouse.wheel(0, -Math.round(view / 3))
    await settled(page)
  }
  expect(await askedAtRest(page)).toEqual([])
})

test('a_selection_holds_its_pages_until_it_is_collapsed_and_the_reads_go_on', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  const ended = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/projects/${harbor.id}/intents?state=ended`)
  const i1 = ended.items.find(i => i.no === 1)!
  await signedIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${i1.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  // The reader selects the text of the newest message that has one (a card has none).
  const newest = (await list(page).locator('[data-message]:has([data-text])').last().getAttribute('data-message'))!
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
  await wheelUntil(page, -2000, async () => (await list(page).getAttribute('data-first')) === all[0]!.id)
  await settled(page)
  await expect(page.locator(`[data-message="${newest}"]`)).toBeAttached()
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
  await signedIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${i1.id}`)
  await expect(list(page)).toHaveAttribute('data-end', '')
  await settled(page)
  // A control in a row near the bottom has the focus (as a clicked button keeps it in Chromium;
  // focused here without acting on it) and the reader goes up: the focus holds no page, and the
  // reads go on past the pages around the view.
  const control = list(page).locator('[data-message] button:visible').last()
  await control.focus()
  expect(await control.evaluate(c => document.activeElement === c && c.closest('[data-message]') !== null)).toBe(true)
  const all = await whole(d, `intent:${i1.id}`)
  expect(all.length, 'more pages than the zone holds').toBeGreaterThan(200)
  await wheelUntil(page, -2000, async () => (await list(page).getAttribute('data-first')) === all[0]!.id)
  await settled(page)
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
    await signedIn(page, d)
    await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${i1.id}`)
    await expect(list(page)).toHaveAttribute('data-end', '')
    await settled(page)
    const fulls: string[] = []
    page.on('request', r => r.url().includes(`/api/messages/${long}`) && fulls.push(r.url()))
    await page.locator(`[data-message="${long}"] [data-show-all]`).click()
    await expect(page.locator(`[data-message="${long}"] [data-text]`)).toContainText('line 400 of a long message')
    // Up until its page is dropped, then back down to it.
    await wheelUntil(page, -2000, async () => (await page.locator(`[data-message="${long}"]`).count()) === 0)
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
    await signedIn(page, d)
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
