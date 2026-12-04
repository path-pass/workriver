import { describe, expect, it } from 'vitest'
import { Hub } from './live'
import { toTheEnd, type Page } from './pages'
import type { Notice } from './places'

/** A read the test ends by hand. */
function controlled() {
  const pending: (() => void)[] = []
  let count = 0
  return {
    read: () => {
      count += 1
      return new Promise<void>(res => pending.push(res))
    },
    finish: async () => {
      pending.shift()?.()
      await new Promise(r => setTimeout(r, 0))
    },
    get count() {
      return count
    },
  }
}

const task: Notice = { kinds: ['work'], places: [{ project: 'p', intent: 'i' }] }
const tick = () => new Promise(r => setTimeout(r, 0))

describe('the views and the stream (page.md 14.3, 21.2 rule 4)', () => {
  it('a_view_reads_once_however_many_notices_came', async () => {
    const hub = new Hub({ hidden: () => false }, () => 0, () => {})
    const c = controlled()
    hub.open({ kinds: ['work'], place: { project: 'p', intent: 'i' }, read: c.read })
    expect(c.count).toBe(1)
    for (let k = 0; k < 7; k++) hub.notice(task)
    expect(c.count).toBe(1)
    await c.finish()
    expect(c.count).toBe(2)
    await c.finish()
    expect(c.count).toBe(2)
    // A notice when nothing is in flight: one read.
    hub.notice(task)
    expect(c.count).toBe(3)
  })

  it('a_hidden_tab_reads_nothing_then_catches_up_to_the_end', async () => {
    let hidden = false
    const hub = new Hub({ hidden: () => hidden }, () => 0, () => {})
    // A list of three pages: shown again, the view reads it to its end.
    const pages: Page<number>[] = [{ items: [1, 2], next: 'a' }, { items: [3, 4], next: 'b' }, { items: [5] }]
    const asked: (string | undefined)[] = []
    let shown: number[] = []
    hub.open({
      kinds: ['work'],
      place: { project: 'p' },
      read: async life => {
        shown = await toTheEnd(async after => {
          asked.push(after)
          return pages[asked.length - 1]!
        }, life)
      },
    })
    await tick()
    expect(shown).toEqual([1, 2, 3, 4, 5])
    hidden = true
    asked.length = 0
    for (let k = 0; k < 4; k++) hub.notice(task)
    hub.first({ stream: 's', page_machine: null })
    await tick()
    expect(asked).toEqual([])
    hidden = false
    hub.shown()
    await tick()
    expect(asked).toEqual([undefined, 'a', 'b'])
    // A second "shown" owes nothing.
    hub.shown()
    await tick()
    expect(asked).toHaveLength(3)
  })

  it('every first event reads every open view again, and a notice elsewhere reads nothing', async () => {
    const hub = new Hub({ hidden: () => false }, () => 0, () => {})
    let here = 0
    let there = 0
    hub.open({ kinds: ['work'], place: { project: 'p', intent: 'i' }, read: async () => void (here += 1) })
    hub.open({ kinds: ['work'], place: { project: 'p', intent: 'i2' }, read: async () => void (there += 1) })
    await tick()
    hub.notice(task)
    await tick()
    expect([here, there]).toEqual([2, 1])
    hub.first({ stream: 's', page_machine: { n: 1, machine: 'm' } })
    await tick()
    expect([here, there]).toEqual([3, 2])
    hub.lost()
    expect(hub.connection.connected).toBe(false)
    hub.first({ stream: 's2', page_machine: { n: 1, machine: 'm' } })
    await tick()
    expect([here, there]).toEqual([4, 3])
    expect(hub.connection.connected).toBe(true)
  })

  it('a first event under another page machine reloads, and reads nothing', async () => {
    let reloads = 0
    const hub = new Hub({ hidden: () => false }, () => 0, () => void (reloads += 1))
    let reads = 0
    hub.open({ kinds: ['work'], place: 'everything', read: async () => void (reads += 1) })
    hub.first({ stream: 's', page_machine: { n: 1, machine: 'm' } })
    await tick()
    expect([reloads, reads]).toEqual([0, 2])
    hub.first({ stream: 's2', page_machine: { n: 2, machine: 'm' } })
    await tick()
    expect([reloads, reads]).toEqual([1, 2])
  })

  it('a_read_that_pages_starts_no_request_after_its_view_closed_or_the_tab_hid', async () => {
    let hidden = false
    const hub = new Hub({ hidden: () => hidden }, () => 0, () => {})
    // Closed: page one's answer comes after the view closed; page two is never asked for.
    let finish!: () => void
    const asked: (string | undefined)[] = []
    const r = hub.open({
      kinds: ['work'],
      place: 'everything',
      read: async life => {
        await toTheEnd(async after => {
          asked.push(after)
          if (!after) {
            await new Promise<void>(ok => (finish = ok))
            return { items: [1], next: 'second' }
          }
          return { items: [2] }
        }, life)
      },
    })
    expect(asked).toEqual([undefined])
    hidden = true
    hub.closeView(r)
    finish()
    await tick()
    expect(asked).toEqual([undefined])

    // Hidden: it stops, and shown again it reads from the start to the end.
    hidden = false
    const seen: (string | undefined)[] = []
    let hold!: () => void
    let shown: number[] = []
    hub.open({
      kinds: ['work'],
      place: 'everything',
      read: async life => {
        shown = await toTheEnd(async after => {
          seen.push(after)
          if (!after && seen.length === 1) {
            await new Promise<void>(ok => (hold = ok))
            return { items: [1], next: 'second' }
          }
          return after ? { items: [2] } : { items: [1], next: 'second' }
        }, life)
      },
    })
    hidden = true
    hold()
    await tick()
    expect(seen).toEqual([undefined])
    expect(shown).toEqual([])
    hidden = false
    hub.shown()
    await tick()
    expect(seen).toEqual([undefined, undefined, 'second'])
    expect(shown).toEqual([1, 2])
  })
})
