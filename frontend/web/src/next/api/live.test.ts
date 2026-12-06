import { describe, expect, it } from 'vitest'
import { going, Hub, type Life } from './live'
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

/** A read of several requests, as a conversation's catching up is: each after the first only while its view lives. */
async function steps<T>(ask: (k: number) => Promise<{ items: T[]; more: boolean }>, life: Life): Promise<T[]> {
  const all: T[] = []
  for (let k = 0; ; k++) {
    if (k > 0) going(life)
    const p = await ask(k)
    all.push(...p.items)
    if (!p.more) return all
  }
}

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
    // A read of three requests: shown again, the view reads it to its end.
    const pages = [{ items: [1, 2], more: true }, { items: [3, 4], more: true }, { items: [5], more: false }]
    const asked: number[] = []
    let shown: number[] = []
    hub.open({
      kinds: ['work'],
      place: { project: 'p' },
      read: async life => {
        shown = await steps(async k => {
          asked.push(k)
          return pages[k]!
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
    expect(asked).toEqual([0, 1, 2])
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

  it('a_read_of_several_requests_starts_no_request_after_its_view_closed_or_the_tab_hid', async () => {
    let hidden = false
    const hub = new Hub({ hidden: () => hidden }, () => 0, () => {})
    // Closed: page one's answer comes after the view closed; page two is never asked for.
    let finish!: () => void
    const asked: number[] = []
    const r = hub.open({
      kinds: ['work'],
      place: 'everything',
      read: async life => {
        await steps(async k => {
          asked.push(k)
          if (k === 0) {
            await new Promise<void>(ok => (finish = ok))
            return { items: [1], more: true }
          }
          return { items: [2], more: false }
        }, life)
      },
    })
    expect(asked).toEqual([0])
    hub.closeView(r)
    finish()
    await tick()
    expect(asked).toEqual([0])

    // Hidden: it stops, and shown again it reads from the start to the end.
    const seen: number[] = []
    let hold!: () => void
    let shown: number[] = []
    hub.open({
      kinds: ['work'],
      place: 'everything',
      read: async life => {
        shown = await steps(async k => {
          seen.push(k)
          if (k === 0 && seen.length === 1) {
            await new Promise<void>(ok => (hold = ok))
            return { items: [1], more: true }
          }
          return k > 0 ? { items: [2], more: false } : { items: [1], more: true }
        }, life)
      },
    })
    hidden = true
    hold()
    await tick()
    expect(seen).toEqual([0])
    expect(shown).toEqual([])
    hidden = false
    hub.shown()
    await tick()
    expect(seen).toEqual([0, 0, 1])
    expect(shown).toEqual([1, 2])
  })
})
