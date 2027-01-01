// The sound for Needs you: a new row plays, what was there on load does not, several at once
// play once (in all open tabs), with the sound off nothing plays.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { chime, claim, QUIET_MS, rowSound, type Sounding } from './sound'

// Rows by key, each coming once.
const rows = (...keys: string[]): Sounding[] => keys.map(key => ({ key, once: `${key}@1` }))
// One tab: whether a list of rows plays there, as it would be decided right before the tones.
const tab = (now: () => number) => {
  const step = rowSound()
  return (rs: Sounding[], wanted: boolean) => { const once = step(rs, wanted); return once.length > 0 && claim(once, now()) }
}

describe('when Needs you plays', () => {
  // What was played is shared by the tabs, in localStorage.
  beforeEach(() => localStorage.clear())
  const clock = () => { let t = 1_000_000; const now = () => t; return { now, pass: (ms: number) => { t += ms } } }

  it('plays for a new row, not for the rows there when the page loaded', () => {
    const { now, pass } = clock()
    const play = tab(now)
    expect(play(rows('gate:u1:2', 'agent:s1'), true)).toBe(false)
    pass(60_000)
    expect(play(rows('gate:u1:2', 'agent:s1'), true)).toBe(false)
    expect(play(rows('gate:u1:2', 'agent:s1', 'message:w1'), true)).toBe(true)
  })

  it('does not play for a row that only changed or left', () => {
    const play = tab(clock().now)
    play(rows('machine:here:swap', 'message:w1'), true)
    // The same keys: an alert rising to critical.
    expect(play(rows('machine:here:swap', 'message:w1'), true)).toBe(false)
    expect(play(rows('message:w1'), true)).toBe(false)
  })

  it('plays once for several rows at once, and once for a burst over a few seconds', () => {
    const { now, pass } = clock()
    const play = tab(now)
    play([], true)
    expect(play(rows('gate:u1:2', 'gate:u1:3', 'agent:s1'), true)).toBe(true)
    pass(1000)
    expect(play(rows('gate:u1:2', 'gate:u1:3', 'agent:s1', 'agent:s2'), true)).toBe(false)
    pass(QUIET_MS)
    expect(play(rows('gate:u1:2', 'gate:u1:3', 'agent:s1', 'agent:s2', 'agent:s3'), true)).toBe(true)
  })

  it('plays nothing while off, and not later for rows that came then', () => {
    const play = tab(clock().now)
    play([], false)
    expect(play(rows('gate:u1:2'), false)).toBe(false)
    expect(play(rows('gate:u1:2'), true)).toBe(false)
    expect(play(rows('gate:u1:2', 'gate:u1:3'), true)).toBe(true)
  })
})

describe('what plays', () => {
  beforeEach(() => localStorage.clear())

  it('plays once for the same row in two open tabs', () => {
    let t = 10_000_000
    const one = tab(() => t), two = tab(() => t)
    one(rows('gate:u1:2'), true); two(rows('gate:u1:2'), true)
    expect(one(rows('gate:u1:2', 'agent:s1'), true)).toBe(true)
    t += 300
    expect(two(rows('gate:u1:2', 'agent:s1'), true)).toBe(false)
    t += QUIET_MS
    expect(two(rows('gate:u1:2', 'agent:s1', 'agent:s2'), true)).toBe(true)
  })

  it('plays once for a row that another tab sees more than the quiet time later', () => {
    let t = 10_000_000
    const one = tab(() => t), two = tab(() => t)
    one([], true); two([], true)
    expect(one(rows('gate:u1:2'), true)).toBe(true)
    t += QUIET_MS + 100
    expect(two(rows('gate:u1:2'), true)).toBe(false)
  })

  it('plays for a row that comes again, in any tab', () => {
    let t = 10_000_000
    const one = tab(() => t), two = tab(() => t)
    one([], true); two([], true)
    expect(one([{ key: 'agent:s1', once: 'agent:s1@1' }], true)).toBe(true)
    one([], true); two([], true)
    t += QUIET_MS + 100
    // The same agent asks again: the row comes a second time.
    expect(two([{ key: 'agent:s1', once: 'agent:s1@2' }], true)).toBe(true)
  })
})

describe('the sound', () => {
  beforeEach(() => localStorage.clear())
  afterEach(() => vi.unstubAllGlobals())

  // A stand-in for the browser's AudioContext: records the notes started.
  const fake = (state: 'running' | 'suspended', resumes: boolean) => {
    const started: number[] = []
    const param = { value: 0, setValueAtTime() {}, linearRampToValueAtTime() {}, exponentialRampToValueAtTime() {} }
    class Ctx {
      state = state
      currentTime = 0
      destination = {}
      resume() { if (resumes) this.state = 'running'; return resumes ? Promise.resolve() : new Promise<void>(() => {}) }
      createGain() { return { gain: { ...param }, connect: (d: unknown) => d } }
      createOscillator() { const o = { type: '', frequency: { value: 0 }, connect: (g: unknown) => g, start: () => started.push(o.frequency.value), stop() {} }; return o }
    }
    vi.stubGlobal('AudioContext', Ctx)
    return started
  }

  it('plays two notes, or none and says so when the browser holds it back', async () => {
    vi.resetModules()
    const held = fake('suspended', false)
    const blocked = await import('./sound')
    expect(await blocked.chime(['gate:u1:2@1'])).toBe(false)
    expect(held).toEqual([])

    vi.resetModules()
    const notes = fake('suspended', true)
    const allowed = await import('./sound')
    expect(await allowed.chime(['gate:u1:2@1'])).toBe(true)
    expect(notes).toEqual([660, 880])
  })

  it('a tab the browser holds back leaves the sound to a tab that can play', async () => {
    // The held tab sees the new gate first; the other a moment later.
    vi.resetModules()
    const heldNotes = fake('suspended', false)
    const held = await import('./sound')
    const first = held.rowPlayer()
    await first([], true)
    expect(await first(rows('gate:u1:2'), true)).toBe(false)
    expect(heldNotes).toEqual([])

    vi.resetModules()
    const notes = fake('running', true)
    const open = await import('./sound')
    const second = open.rowPlayer()
    await second([], true)
    expect(await second(rows('gate:u1:2'), true)).toBe(true)
    expect(notes).toEqual([660, 880])
  })

  it('without Web Audio, says it could not', async () => {
    vi.stubGlobal('AudioContext', undefined)
    expect(await chime(['gate:u1:2@1'])).toBe(false)
  })
})
