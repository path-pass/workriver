import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { Refused, Unreachable } from './client'
import { going, Live, READ_EVERY_MS, type Life } from './live'
import { parseNotice, RETRY_MS, type Notice } from './stream'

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

  it('a_view_hears_each_notice_of_its_kinds_and_that_the_stream_is_there_with_nothing_named', async () => {
    const live = new Live({ hidden: () => false }, () => 0)
    const c = controlled()
    const heard: (Notice | undefined)[] = []
    live.open({ kinds: ['work', 'chat'], read: c.read, heard: n => heard.push(n) })
    live.first()
    live.notice(task)
    live.notice({ kinds: ['agents'] })
    live.notice({ kinds: ['chat', 'agents'] })
    expect(heard).toEqual([undefined, task, { kinds: ['chat', 'agents'] }])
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

describe('a read that got no answer (page.md 11, 14.3)', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())

  /** A page connected and at rest, its one view's reads failing while `down` says how. */
  async function connected() {
    const s = { hidden: false, down: null as Error | null, reads: 0 }
    const live = new Live({ hidden: () => s.hidden }, () => 0)
    live.first()
    const view = live.open({
      kinds: ['work'],
      read: async () => {
        s.reads += 1
        if (s.down) throw s.down
      },
    })
    await pass()
    expect([s.reads, vi.getTimerCount()], 'connected and idle: no timer').toEqual([1, 0])
    return { s, live, view }
  }
  const wait = (ms: number) => vi.advanceTimersByTimeAsync(ms)

  it('is made again with no notice, after the pauses of the stream, until it is answered; then no timer is left', async () => {
    const { s, live } = await connected()
    s.down = new Unreachable()
    live.notice(task)
    await tick()
    expect(s.reads).toBe(2)
    // The last pause repeats, however many tries got no answer.
    let made = 2
    for (const ms of [...RETRY_MS, RETRY_MS.at(-1)!, RETRY_MS.at(-1)!]) {
      await wait(ms - 1)
      expect(s.reads, `not before ${ms} ms`).toBe(made)
      await wait(1)
      expect(s.reads, `once after ${ms} ms`).toBe(++made)
    }
    s.down = null
    await wait(RETRY_MS.at(-1)!)
    expect(s.reads).toBe(++made)
    await pass()
    expect(vi.getTimerCount()).toBe(0)
    // Answered: the next failure starts from the first pause again.
    s.down = new Unreachable()
    live.notice(task)
    await wait(RETRY_MS[0])
    expect(s.reads).toBe(made + 2)
  })

  it('is made by a notice that comes first, and not once more by the timer', async () => {
    const { s, live } = await connected()
    s.down = new Unreachable()
    live.notice(task)
    await pass()
    s.down = null
    live.notice(task)
    await tick()
    expect(s.reads).toBe(3)
    await wait(60_000)
    expect([s.reads, vi.getTimerCount()]).toEqual([3, 0])
    // Nor is it owed any more.
    live.shown()
    await pass()
    expect(s.reads).toBe(3)
  })

  it('sends nothing while hidden and sets no further timer; shown again it is read at once', async () => {
    const { s, live } = await connected()
    s.down = new Unreachable()
    live.notice(task)
    await pass()
    s.hidden = true
    await wait(60_000)
    expect([s.reads, vi.getTimerCount()]).toEqual([2, 0])
    s.hidden = false
    s.down = null
    live.shown()
    await tick()
    expect(s.reads).toBe(3)
    await wait(60_000)
    expect([s.reads, vi.getTimerCount()]).toEqual([3, 0])
  })

  it('that failed while the tab was hidden waits for the tab', async () => {
    const { s, live } = await connected()
    let fail!: () => void
    live.open({ kinds: [], read: () => new Promise((_, no) => (fail = () => no(new Unreachable()))) })
    await pass()
    s.hidden = true
    fail()
    await tick()
    expect(vi.getTimerCount()).toBe(0)
    const again = fail
    s.hidden = false
    live.shown()
    expect(fail, 'read again').not.toBe(again)
  })

  it('is not made again once its view closed', async () => {
    const { s, live, view } = await connected()
    s.down = new Unreachable()
    live.notice(task)
    await pass()
    live.closeView(view)
    expect(vi.getTimerCount()).toBe(0)
    await wait(60_000)
    expect(s.reads).toBe(2)
  })

  it('waits for the stream when that went away too, and is read on its first event', async () => {
    const { s, live } = await connected()
    s.down = new Unreachable()
    live.notice(task)
    await pass()
    live.lost()
    expect(vi.getTimerCount()).toBe(0)
    // One that fails with the stream away sets none either.
    live.notice(task)
    await pass()
    expect([s.reads, vi.getTimerCount()]).toEqual([3, 0])
    s.down = null
    live.first()
    await pass()
    expect([s.reads, vi.getTimerCount()]).toEqual([4, 0])
  })

  it('is not one the service refused: that is an answer', async () => {
    const { s, live } = await connected()
    s.down = new Refused(503, { kind: 'broken', code: 'http.503', params: {}, message: '' })
    live.notice(task)
    await wait(60_000)
    expect([s.reads, vi.getTimerCount()]).toEqual([2, 0])
  })
})

describe('a read that failed under what is still shown (page.md 11)', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())
  const fault = (code: string) => new Refused(500, { kind: 'broken', code, params: {}, message: code })

  /** Two views of kinds of their own, each read ending as `ends` says. */
  function two() {
    const ends: Record<'work' | 'chat', Error | null> = { work: null, chat: null }
    const reads = { work: 0, chat: 0 }
    const live = new Live({ hidden: () => false }, () => 0)
    live.first()
    const open = (kind: 'work' | 'chat') =>
      live.open({
        kinds: [kind],
        read: async () => {
          reads[kind] += 1
          if (ends[kind]) throw ends[kind]
        },
      })
    return { ends, reads, live, work: open('work'), chat: open('chat') }
  }

  it('is told until that view is read, whatever the others read', async () => {
    const { ends, live } = two()
    const told: unknown[] = []
    live.subscribe(() => told.at(-1) !== live.failure && told.push(live.failure))
    await pass()
    expect(live.failure).toBeUndefined()
    ends.work = fault('one')
    live.notice(task)
    await pass()
    expect(live.failure).toBe(ends.work)
    live.notice({ kinds: ['chat'] })
    await pass()
    expect(live.failure).toBe(ends.work)
    // A read with no answer tells nothing new of it.
    const one = ends.work
    ends.work = new Unreachable()
    live.notice(task)
    await tick()
    expect(live.failure).toBe(one)
    ends.work = null
    await vi.advanceTimersByTimeAsync(RETRY_MS[0])
    expect(live.failure).toBeUndefined()
    expect(told).toEqual([one, undefined])
  })

  it('is read again by the user, and only the views that failed are', async () => {
    const { ends, reads, live } = two()
    await pass()
    ends.work = fault('one')
    live.notice(task)
    await pass()
    ends.work = null
    live.readAgain()
    await pass()
    expect([reads, live.failure]).toEqual([{ work: 3, chat: 1 }, undefined])
  })

  it('goes with its view, and another that failed is told then', async () => {
    const { ends, live, work } = two()
    await pass()
    ends.work = fault('one')
    ends.chat = fault('two')
    live.notice({ kinds: ['work', 'chat'] })
    await pass()
    expect(live.failure).toBe(ends.work)
    live.closeView(work)
    expect(live.failure).toBe(ends.chat)
  })
})
