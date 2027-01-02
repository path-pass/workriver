// What counts as read (page.md 7.1, W24): the place is read up to the last message to the user
// below which every unread one has been on screen, whole (a taller row: its top), while the page's
// window was in front. The browser's own observer is replaced by one the test drives; the real one is
// the e2e test's (e2e/conversation.spec.ts).
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Message } from '../api/messages'
import { onScreen, readUpTo, Seen } from './seen'

const m = (id: string, pos: number) => ({ id, pos }) as Message
const box = (top: number, height: number) => ({ top, bottom: top + height, height }) as DOMRectReadOnly

describe('the rule', () => {
  it('reads up to the last unread before the first one not seen', () => {
    const unread = [m('c', 30), m('a', 10), m('b', 20)]
    expect(readUpTo(unread, new Set())).toBeNull()
    expect(readUpTo(unread, new Set(['a', 'c']))).toBe(10)
    expect(readUpTo(unread, new Set(['a', 'b', 'c']))).toBe(30)
    // An unseen one keeps the position behind it.
    expect(readUpTo(unread, new Set(['b', 'c']))).toBeNull()
  })

  it('on screen: a whole row inside the visible box, no pixel out; a row taller than the box, its top edge inside', () => {
    const entry = (row: DOMRectReadOnly, ratio: number, list = box(100, 400)) => ({ isIntersecting: ratio > 0, intersectionRatio: ratio, boundingClientRect: row, rootBounds: list })
    expect(onScreen(entry(box(200, 50), 1), true)).toBe(true)
    expect(onScreen(entry(box(480, 50), 0.4), true)).toBe(false)
    // 5 px of a 600 px row out of a 1000 px box: not whole.
    expect(onScreen(entry(box(405, 600), 595 / 600, box(0, 1000)), true)).toBe(false)
    // Taller than the box: its top edge, observed on its own.
    expect(onScreen(entry(box(300, 900), 0.22), true)).toBe(true)
    expect(onScreen(entry(box(-300, 900), 0.44), false)).toBe(false)
    expect(onScreen(entry(box(600, 50), 0), false)).toBe(false)
  })
})

describe('the watch', () => {
  let observers: { cb: IntersectionObserverCallback; rows: Set<Element>; root?: Element | Document | null }[]
  let visibility: DocumentVisibilityState
  let focus: boolean
  beforeEach(() => {
    observers = []
    visibility = 'visible'
    focus = true
    vi.spyOn(document, 'visibilityState', 'get').mockImplementation(() => visibility)
    vi.spyOn(document, 'hasFocus').mockImplementation(() => focus)
    vi.stubGlobal(
      'IntersectionObserver',
      class {
        rows = new Set<Element>()
        constructor(cb: IntersectionObserverCallback, o?: IntersectionObserverInit) {
          observers.push({ cb, rows: this.rows, root: o?.root })
        }
        observe(r: Element) {
          this.rows.add(r)
        }
        unobserve(r: Element) {
          this.rows.delete(r)
        }
        disconnect() {
          this.rows.clear()
        }
      },
    )
  })
  afterEach(() => {
    vi.unstubAllGlobals()
    vi.restoreAllMocks()
  })

  const list = box(0, 400)
  const tell = (e: Partial<IntersectionObserverEntry>) => observers.at(-1)!.cb([{ rootBounds: list, ...e } as IntersectionObserverEntry], {} as IntersectionObserver)
  const show = (row: Element, whole: boolean) => tell({ target: row, isIntersecting: true, intersectionRatio: whole ? 1 : 0.3, boundingClientRect: box(10, 50) })
  /** A row and its top edge (Message.tsx). */
  const made = () => {
    const row = document.createElement('div')
    const top = row.appendChild(document.createElement('span'))
    return { row, top }
  }
  const watched = (s: Seen, id: string) => {
    const { row, top } = made()
    s.watch(row, top, id)
    return row
  }
  const settle = () => new Promise(r => setTimeout(r, 0))

  it('marks read as rows come on screen in order, never past one not seen, and only while the page is visible', async () => {
    const marks: number[] = []
    const s = new Seen({ channel: 'intent', id: 'i' }, () => {}, async (_, upto) => void marks.push(upto))
    s.open()
    const [a, b, c] = ['a', 'b', 'c'].map(id => watched(s, id))
    s.setUnread([m('a', 1), m('b', 2), m('c', 3)])
    show(b!, true)
    await settle()
    expect(marks).toEqual([])
    show(a!, false)
    await settle()
    expect(marks).toEqual([])
    show(a!, true)
    await settle()
    expect(marks).toEqual([2])
    visibility = 'hidden'
    show(c!, true)
    await settle()
    expect(marks).toEqual([2])
    visibility = 'visible'
    document.dispatchEvent(new Event('visibilitychange'))
    ;[a, b, c].forEach(r => show(r!, true))
    await settle()
    expect(marks).toEqual([2, 3])
    s.close()
  })

  it('counts what is on screen only while the window is in front: beside another it is not read; as the window gets the focus it is, with no scroll', async () => {
    const marks: number[] = []
    const s = new Seen({ channel: 'intent', id: 'i' }, () => {}, async (_, upto) => void marks.push(upto))
    s.open()
    const a = watched(s, 'a')
    s.setUnread([m('a', 1)])
    focus = false
    show(a, true)
    await settle()
    document.dispatchEvent(new Event('visibilitychange'))
    s.setUnread([m('a', 1)])
    await settle()
    expect(marks).toEqual([])
    focus = true
    window.dispatchEvent(new Event('focus'))
    // Observed again, which the browser answers with where the row is now, whether it moved or not.
    expect(observers).toHaveLength(2)
    expect(observers[1]!.rows.has(a)).toBe(true)
    show(a, true)
    await settle()
    expect(marks).toEqual([1])
    s.close()
  })

  it('as the window comes to the front, where a row was last observed decides nothing: one gone since has not been seen', async () => {
    for (const event of [() => window.dispatchEvent(new Event('focus')), () => document.dispatchEvent(new Event('visibilitychange'))]) {
      const marks: number[] = []
      const s = new Seen({ channel: 'intent', id: 'i' }, () => {}, async (_, upto) => void marks.push(upto))
      s.open()
      const a = watched(s, 'a')
      s.setUnread([m('a', 1)])
      focus = false
      show(a, true)
      const before = observers.at(-1)!
      focus = true
      event()
      // What the observer before had still to say is of before, too.
      before.cb([{ rootBounds: list, target: a, isIntersecting: true, intersectionRatio: 1, boundingClientRect: box(10, 50) } as unknown as IntersectionObserverEntry], {} as IntersectionObserver)
      await settle()
      expect(marks).toEqual([])
      tell({ target: a, isIntersecting: false, intersectionRatio: 0, boundingClientRect: box(-70, 50) })
      await settle()
      expect(marks).toEqual([])
      s.close()
    }
  })

  it('a row that left the screen while another window was in front has not been seen', async () => {
    const marks: number[] = []
    const s = new Seen({ channel: 'intent', id: 'i' }, () => {}, async (_, upto) => void marks.push(upto))
    s.open()
    const a = watched(s, 'a')
    s.setUnread([m('a', 1)])
    focus = false
    show(a, true)
    show(a, false)
    focus = true
    window.dispatchEvent(new Event('focus'))
    await settle()
    expect(marks).toEqual([])
    s.close()
  })

  it('a failed mark is told, and tried again when asked', async () => {
    const failed = vi.fn()
    const mark = vi.fn().mockRejectedValueOnce(new Error('no')).mockResolvedValue({})
    const s = new Seen({ channel: 'intent', id: 'i' }, failed, mark)
    s.open()
    const a = watched(s, 'a')
    s.setUnread([m('a', 1)])
    show(a, true)
    await settle()
    expect(failed).toHaveBeenCalledTimes(1)
    s.retry()
    await settle()
    expect(mark).toHaveBeenCalledTimes(2)
    s.close()
  })

  it('watches its rows again when opened again (a conversation drawn again)', () => {
    const s = new Seen({ channel: 'intent', id: 'i' }, () => {}, async () => {})
    s.open()
    const a = watched(s, 'a')
    s.close()
    s.open()
    expect(observers.at(-1)!.rows.has(a)).toBe(true)
    s.close()
  })

  it('a row taller than the list is seen once its top edge has been inside it', async () => {
    const marks: number[] = []
    const s = new Seen({ channel: 'intent', id: 'i' }, () => {}, async (_, upto) => void marks.push(upto))
    s.open()
    const { row, top } = made()
    s.watch(row, top, 'a')
    s.setUnread([m('a', 1)])
    expect(observers.at(-1)!.rows.has(top)).toBe(true)
    // Its middle fills the list; its top is above it.
    tell({ target: row, isIntersecting: true, intersectionRatio: 0.2, boundingClientRect: box(-900, 2000) })
    tell({ target: top, isIntersecting: false, intersectionRatio: 0, boundingClientRect: box(-900, 0) })
    await settle()
    expect(marks).toEqual([])
    tell({ target: top, isIntersecting: true, intersectionRatio: 1, boundingClientRect: box(30, 0) })
    await settle()
    expect(marks).toEqual([1])
    s.close()
  })
  it('two views of one place know what was seen in either: the newest opened on its own marks nothing, until the older one was seen in the list', async () => {
    const marks: number[] = [], seen = new Set<string>()
    const two = [0, 1].map(() => new Seen({ channel: 'intent', id: 'i' }, () => {}, async (_, upto) => void marks.push(upto), seen)) as [Seen, Seen]
    for (const s of two) {
      s.open()
      s.setUnread([m('older', 1), m('newest', 2)])
    }
    const [page, conversation] = two
    const own = watched(page, 'newest')
    show(own, true)
    await settle()
    expect(marks).toEqual([])
    const row = watched(conversation, 'older')
    show(row, true)
    await settle()
    expect(marks).toEqual([2])
    two.forEach(s => s.close())
  })

  it('in the page of one thing a row is on screen inside both its list and the page; taller than its list, its top edge is enough', async () => {
    const marks: number[] = []
    const s = new Seen({ channel: 'intent', id: 'i' }, () => {}, async (_, upto) => void marks.push(upto))
    const page = document.createElement('div'), inner = page.appendChild(document.createElement('div'))
    page.dataset.answerPage = inner.dataset.conversationList = ''
    Object.defineProperty(inner, 'clientHeight', { value: 200 })
    const { row, top } = made()
    inner.append(row)
    s.watch(row, top, 'a')
    s.setUnread([m('a', 1)])
    expect(observers.at(-1)!.root).toBe(page)
    tell({ target: row, isIntersecting: true, intersectionRatio: 0.6, boundingClientRect: box(250, 300) })
    tell({ target: top, isIntersecting: true, intersectionRatio: 1, boundingClientRect: box(250, 0) })
    await settle()
    expect(marks).toEqual([1])
    s.close()
  })
})
