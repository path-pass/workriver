// The browser delivers workriver notifications only when the user has enabled them.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { notify, NOTICE_CHARS } from './notice'

describe('a browser notification', () => {
  const made: { title: string; options: NotificationOptions }[] = []
  beforeEach(() => {
    made.length = 0
    vi.stubGlobal('Notification', Object.assign(function (this: object, title: string, options: NotificationOptions) { made.push({ title, options }) }, { permission: 'granted' }))
    localStorage.setItem('workriver.notify', '1')
  })
  afterEach(() => { vi.unstubAllGlobals(); localStorage.clear() })

  it('uses the browser’s default persistence for a machine alert', () => {
    notify('This machine: Swap 5.2 GB', 'Warning: over 4 GB', 'alert:box:swap:0:warn', { stay: false })
    expect(made).toEqual([{ title: 'This machine: Swap 5.2 GB', options: { body: 'Warning: over 4 GB', tag: 'workriver:alert:box:swap:0:warn' } }])
  })

  it('stays until clicked only when asked to; a click does what it opens', () => {
    const open = vi.fn()
    notify('ja-impl is waiting for you', 'topic', 'agent:s1', { open, stay: true })
    notify('A message to you', 'first line', 'message:m1', { open, stay: false })
    expect(made.map(m => m.options.requireInteraction)).toEqual([true, undefined])
  })

  it('a title and a body are each cut to one bound, never a character split; a short one is whole (P2-4)', () => {
    const long = 'x'.repeat(4096)
    notify(long, long, 'message:m1', { stay: false })
    const { title, options } = made[0]!
    expect([[...title].length, [...options.body!].length]).toEqual([NOTICE_CHARS, NOTICE_CHARS])
    expect([title.endsWith('x…'), options.body!.endsWith('x…')]).toEqual([true, true])
    // A character outside the first plane at the bound is kept whole or left out, never halved.
    const faces = '\u{1f600}'.repeat(4096)
    notify('t', faces, 'message:m2', { stay: false })
    expect(made[1]!.options.body).toBe('\u{1f600}'.repeat(NOTICE_CHARS - 1) + '…')
    notify('short', 'first line', 'message:m3', { stay: false })
    expect([made[2]!.title, made[2]!.options.body]).toEqual(['short', 'first line'])
  })

  it("a mark of a character drawn visible (⟨U+202E⟩) is kept whole or left out at the bound, never cut", () => {
    const mark = '\u27e8U+202E\u27e9'
    for (const at of [NOTICE_CHARS - 4, NOTICE_CHARS - 2]) {
      notify('x'.repeat(at) + mark + 'y'.repeat(300), undefined, `message:m${at}`, { stay: false })
      expect(made.at(-1)!.title).toBe('x'.repeat(at) + '…')
    }
    notify('x'.repeat(NOTICE_CHARS - 10) + mark + 'y'.repeat(300), undefined, 'message:whole', { stay: false })
    expect(made.at(-1)!.title.startsWith('x'.repeat(NOTICE_CHARS - 10) + mark + 'y')).toBe(true)
  })

  it('is not shown while the user has not asked for it', () => {
    localStorage.setItem('workriver.notify', '0')
    notify('ja-impl is waiting for you', undefined, 'agent:s1', { stay: true })
    expect(made).toEqual([])
  })
})
