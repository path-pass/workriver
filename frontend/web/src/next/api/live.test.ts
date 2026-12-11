import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { going, Live, READ_EVERY_MS, type Life } from './live'
import { parseNotice, type Notice } from './stream'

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
      await tick()
    },
    get count() {
      return count
    },
  }
}

const task: Notice = { kinds: ['work'] }
/** The reads' timers run on a clock the test moves. */
const tick = () => vi.advanceTimersByTimeAsync(0)
/** The interval between two reads of a view passes. */
const pass = () => vi.advanceTimersByTimeAsync(READ_EVERY_MS)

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
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())

  it('a_view_hears_each_notice_of_its_kinds_and_not_the_streams_first_event', async () => {
    const live = new Live({ hidden: () => false }, () => 0)
    const c = controlled()
    const heard: Notice[] = []
    live.open({ kinds: ['work', 'chat'], read: c.read, heard: n => heard.push(n) })
    live.first()
    live.notice(task)
    live.notice({ kinds: ['agents'] })
    live.notice({ kinds: ['chat', 'agents'] })
    expect(heard).toEqual([task, { kinds: ['chat', 'agents'] }])
  })

  it('a_view_reads_once_however_many_notices_came', async () => {
    const live = new Live({ hidden: () => false }, () => 0)
    const c = controlled()
    live.open({ kinds: ['work'], read: c.read })
    expect(c.count).toBe(1)
    for (let k = 0; k < 7; k++) live.notice(task)
    expect(c.count).toBe(1)
    await c.finish()
    expect(c.count, 'not before the interval passed').toBe(1)
    await pass()
    expect(c.count).toBe(2)
    await c.finish()
    await pass()
    expect(c.count).toBe(2)
    // A notice when nothing is in flight and the interval passed: one read, at once.
    live.notice(task)
    expect(c.count).toBe(3)
  })

  it('a_view_reads_at_most_once_an_interval_the_first_at_once_and_drops_no_notice', async () => {
    const live = new Live({ hidden: () => false }, () => 0)
    const t0 = Date.now()
    const started: number[] = []
    let inFlight = 0
    let most = 0
    live.open({
      kinds: ['work'],
      read: async () => {
        started.push(Date.now() - t0)
        inFlight += 1
        most = Math.max(most, inFlight)
        // A read slower than the interval, now and then.
        await new Promise(r => setTimeout(r, started.length === 3 ? 300 : 20))
        inFlight -= 1
      },
    })
    // A notice every 10 ms for a second, the last at 990 ms.
    for (let ms = 0; ms < 1000; ms += 10) {
      live.notice(task)
      await vi.advanceTimersByTimeAsync(10)
    }
    await vi.advanceTimersByTimeAsync(1000)
    // At once; then each interval, but never while the slow third read (from 400 ms to 700 ms) runs.
    expect(started).toEqual([0, 200, 400, 700, 900, 1100])
    expect(most, 'never two at once').toBe(1)
  })

  it('a_hidden_tab_reads_nothing_then_catches_up_to_the_end', async () => {
    let hidden = false
    const live = new Live({ hidden: () => hidden }, () => 0)
    // A read of three requests: shown again, the view reads it to its end.
    const pages = [{ items: [1, 2], more: true }, { items: [3, 4], more: true }, { items: [5], more: false }]
    const asked: number[] = []
    let shown: number[] = []
    live.open({
      kinds: ['work'],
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
    for (let k = 0; k < 4; k++) live.notice(task)
    live.first()
    await tick()
    expect(asked).toEqual([])
    hidden = false
    live.shown()
    await pass()
    expect(asked).toEqual([0, 1, 2])
    // A second "shown" owes nothing.
    live.shown()
    await pass()
    expect(asked).toHaveLength(3)
  })

  it('a view that reads while hidden (needs you, the sound or the notification on) reads in a hidden tab only while it says so', async () => {
    const live = new Live({ hidden: () => true }, () => 0)
    let on = true
    let reads = 0
    let other = 0
    live.open({ kinds: ['work'], whileHidden: () => on, read: async () => void (reads += 1) })
    live.open({ kinds: ['work'], read: async () => void (other += 1) })
    await tick()
    expect([reads, other]).toEqual([1, 0])
    await pass()
    live.notice(task)
    await tick()
    expect([reads, other]).toEqual([2, 0])
    // Both switches turned off: hidden as any view, and the read owed till shown.
    on = false
    await pass()
    live.notice(task)
    await tick()
    expect(reads).toBe(2)
  })

  it('every first event reads every open view again, and a notice of another kind reads nothing', async () => {
    const live = new Live({ hidden: () => false }, () => 0)
    let here = 0
    let there = 0
    live.open({ kinds: ['work'], read: async () => void (here += 1) })
    live.open({ kinds: ['chat', 'agents'], read: async () => void (there += 1) })
    await pass()
    live.notice(task)
    await tick()
    expect([here, there]).toEqual([2, 1])
    await pass()
    live.first()
    await tick()
    expect([here, there]).toEqual([3, 2])
    live.lost()
    expect(live.connection.connected).toBe(false)
    await pass()
    live.first()
    await tick()
    expect([here, there]).toEqual([4, 3])
    expect(live.connection.connected).toBe(true)
  })

  it('a_read_of_several_requests_starts_no_request_after_its_view_closed_or_the_tab_hid', async () => {
    let hidden = false
    const live = new Live({ hidden: () => hidden }, () => 0)
    // Closed: page one's answer comes after the view closed; page two is never asked for.
    let finish!: () => void
    const asked: number[] = []
    const r = live.open({
      kinds: ['work'],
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
    live.closeView(r)
    finish()
    await tick()
    expect(asked).toEqual([0])

    // Hidden: it stops, and shown again it reads from the start to the end.
    const seen: number[] = []
    let hold!: () => void
    let shown: number[] = []
    live.open({
      kinds: ['work'],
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
    live.shown()
    await pass()
    expect(seen).toEqual([0, 0, 1])
    expect(shown).toEqual([1, 2])
  })

  it('reads what the stream sends, and nothing that is not a notice', () => {
    expect(parseNotice('{"kinds":["work","chat"]}')).toEqual({ kinds: ['work', 'chat'] })
    expect(parseNotice('nope')).toBeNull()
    expect(parseNotice('{"places":"everywhere"}')).toBeNull()
  })
})
