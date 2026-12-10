// What counts as read (page.md 7.1, W24): the place is read up to the last message to the user
// below which every unread one has been on screen, whole (a taller row: its top), while the page
// was visible. The browser's own observer is replaced by one the test drives; the real one is
// the e2e test's (e2e/conversation.spec.ts).
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Message } from '../api/types'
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

  it('on screen: a whole row inside the visible box; a row taller than the box, its top', () => {
    const list = box(100, 400)
    const entry = (row: DOMRectReadOnly, ratio: number) => ({ isIntersecting: ratio > 0, intersectionRatio: ratio, boundingClientRect: row, rootBounds: list })
    expect(onScreen(entry(box(200, 50), 1))).toBe(true)
    expect(onScreen(entry(box(480, 50), 0.4))).toBe(false)
    expect(onScreen(entry(box(300, 900), 0.22))).toBe(true)
    expect(onScreen(entry(box(-300, 900), 0.44))).toBe(false)
    expect(onScreen(entry(box(600, 50), 0))).toBe(false)
  })
})

describe('the watch', () => {
  let observers: { cb: IntersectionObserverCallback; rows: Set<Element> }[]
  let visibility: DocumentVisibilityState
  beforeEach(() => {
    observers = []
    visibility = 'visible'
    vi.spyOn(document, 'visibilityState', 'get').mockImplementation(() => visibility)
    vi.stubGlobal(
      'IntersectionObserver',
      class {
        rows = new Set<Element>()
        constructor(cb: IntersectionObserverCallback) {
          observers.push({ cb, rows: this.rows })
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
  const show = (row: Element, whole: boolean) =>
    observers.at(-1)!.cb([{ target: row, isIntersecting: true, intersectionRatio: whole ? 1 : 0.3, boundingClientRect: box(10, 50), rootBounds: list } as unknown as IntersectionObserverEntry], {} as IntersectionObserver)
  const settle = () => new Promise(r => setTimeout(r, 0))

  it('marks read as rows come on screen in order, never past one not seen, and only while the page is visible', async () => {
    const marks: number[] = []
    const s = new Seen({ channel: 'intent', id: 'i' }, () => {}, async (_, upto) => void marks.push(upto))
    s.open()
    const [a, b, c] = ['a', 'b', 'c'].map(() => document.createElement('div'))
    s.watch(a!, 'a')
    s.watch(b!, 'b')
    s.watch(c!, 'c')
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
    await settle()
    expect(marks).toEqual([2, 3])
    s.close()
  })

  it('a failed mark is told, and tried again when asked', async () => {
    const failed = vi.fn()
    const mark = vi.fn().mockRejectedValueOnce(new Error('no')).mockResolvedValue({})
    const s = new Seen({ channel: 'intent', id: 'i' }, failed, mark)
    s.open()
    const a = document.createElement('div')
    s.watch(a, 'a')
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
    const a = document.createElement('div')
    s.watch(a, 'a')
    s.close()
    s.open()
    expect(observers.at(-1)!.rows.has(a)).toBe(true)
    s.close()
  })
})
