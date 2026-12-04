// The long channel (page.md 21.7, P2a): a jump lands on its message wherever it is in the
// conversation, and a tab hidden while more than three pages came catches up to the newest
// when shown again (rule 4: page after page, until a page has no `newer`).
import type { Page } from '@playwright/test'
import { project, signIn, type Daemon } from './daemon'
import { expect, settled, test } from './fixtures'

interface Message {
  id: string
}
interface ChatPage {
  messages: Message[]
  older?: string
}

/** The page machine a chat read names, as the session says it. */
async function hub(d: Daemon): Promise<string> {
  const s = await d.api.get<{ page_machine: { n: number; machine: string } }>('/api/session')
  return `${s.page_machine.n}:${s.page_machine.machine}`
}

/** Every message of a channel's main line, oldest first, read back page by page. */
async function whole(d: Daemon, place: string): Promise<Message[]> {
  const h = await hub(d)
  const all: Message[] = []
  let before: string | undefined
  for (;;) {
    const q = new URLSearchParams({ place, hub: h, limit: '200', ...(before ? { before } : {}) })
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

/** Signs in and waits for the page under its session, so that a new address keeps it. */
async function signedIn(page: Page, d: Daemon) {
  await signIn(page, d)
  await expect(page.locator('[data-level="one"]')).toBeVisible()
}

test('a_jump_lands_on_the_message_wherever_it_is', async ({ page, d }) => {
  // `small`'s long channel: harbor's first intent, ended, of some 430 messages (nine pages).
  const harbor = await project(d, 'harbor')
  const ended = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/projects/${harbor.id}/intents?state=ended`)
  const i1 = ended.items.find(i => i.no === 1)!
  const messages = await whole(d, `intent:${i1.id}`)
  expect(messages.length).toBeGreaterThan(400)
  await signedIn(page, d)
  const at = `/p/${harbor.id}/i/${i1.id}`
  // The oldest, one in the middle, the newest: each drawn in view and marked as the one jumped to.
  for (const m of [messages[0]!, messages[Math.floor(messages.length / 2)]!, messages[messages.length - 1]!]) {
    await page.goto(`${new URL(page.url()).origin}${at}#m-${m.id}`)
    const row = page.locator(`[data-message="${m.id}"]`)
    await expect(row).toBeInViewport()
    await expect(row).toHaveAttribute('data-at', '')
    await expect(page.locator('[data-at]')).toHaveCount(1)
  }
  // Paging up from a jump goes on above it, and the bottom of the list goes on below it.
  const middle = Math.floor(messages.length / 2)
  await page.goto(`${new URL(page.url()).origin}${at}#m-${messages[middle]!.id}`)
  await expect(page.locator(`[data-message="${messages[middle]!.id}"]`)).toBeInViewport()
  const held = Number(await list(page).getAttribute('data-count'))
  // Scrolled to the top (again, as a user goes on scrolling: right after the landing the list
  // may still be putting it in place) an older page comes above.
  const scroller = list(page).locator('[data-virtuoso-scroller]')
  await expect
    .poll(async () => {
      await scroller.evaluate(e => (e.scrollTop = 0))
      return Number(await list(page).getAttribute('data-count'))
    })
    .toBeGreaterThan(held)
  // And at its bottom, a newer page below it: this list does not reach the newest.
  await expect(list(page)).not.toHaveAttribute('data-end', '')
  const above = Number(await list(page).getAttribute('data-count'))
  await expect
    .poll(async () => {
      await scroller.evaluate(e => (e.scrollTop = e.scrollHeight))
      return Number(await list(page).getAttribute('data-count'))
    })
    .toBeGreaterThan(above)
  // A message of another channel is not here.
  const other = (await whole(d, `project:${harbor.id}`))[0]!
  await page.goto(`${new URL(page.url()).origin}${at}#m-${other.id}`)
  await expect(page.locator('[data-not-here]').last()).toBeVisible()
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

test('a_reader_moving_the_list_is_not_pulled_back_when_a_page_comes_above', async ({ page, d }) => {
  const harbor = await project(d, 'harbor')
  const ended = await d.api.get<{ items: { id: string; no: number }[] }>(`/api/projects/${harbor.id}/intents?state=ended`)
  const i1 = ended.items.find(i => i.no === 1)!
  await signedIn(page, d)
  await page.goto(`${new URL(page.url()).origin}/p/${harbor.id}/i/${i1.id}`)
  await expect(list(page)).toHaveAttribute('data-count', '50')
  await settled(page)
  // The older page takes a while, so that it comes while the reader moves the view.
  await page.route('**/api/chat?*before=*', async r => {
    await new Promise(ok => setTimeout(ok, 400))
    await r.continue()
  })
  // The reader drags the view by its scrollbar: the scroll moves, no input event comes. Up
  // from near the top (which asks for the older page), 24 px a frame for a second, on into
  // the page that came meanwhile, then still. The row at the top of the view when the reader
  // stops stays there: the list does not put the view back where it was when the page came.
  const r = await list(page)
    .locator('[data-virtuoso-scroller]')
    .evaluate(async s => {
      const list = s.closest<HTMLElement>('[data-conversation-list]')!
      const held = Number(list.dataset.count)
      const frame = () => new Promise(ok => requestAnimationFrame(ok))
      const top = () => {
        const box = s.getBoundingClientRect().top
        const row = [...s.querySelectorAll<HTMLElement>('[data-message]')].find(x => x.getBoundingClientRect().bottom > box)!
        return { id: row.dataset.message!, at: row.getBoundingClientRect().top - box }
      }
      s.scrollTop = 600
      await frame()
      for (let f = 0; f < 60; f++) {
        s.scrollTop -= 24
        await frame()
      }
      const stopped = top()
      await new Promise(ok => setTimeout(ok, 1500))
      const row = s.querySelector<HTMLElement>(`[data-message="${stopped.id}"]`)
      const rests = row ? row.getBoundingClientRect().top - s.getBoundingClientRect().top : Infinity
      return { added: Number(list.dataset.count) - held, moved: Math.abs(rests - stopped.at) }
    })
  expect(r.added, 'the older page came while the view moved').toBe(50)
  expect(r.moved).toBeLessThanOrEqual(5)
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
