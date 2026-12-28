// A message's state line, against page.md section 9's tables row by row, and 7.1's rule of
// where it is drawn.
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { renderToStaticMarkup } from 'react-dom/server'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { Refused } from '../api/client'
import '@/i18n'
import '@/i18n/next'
import type { Message } from '../api/messages'
import type { Said } from '../api/wire'
import { useMinute } from '../lib/clock'
import { form } from './said'
import { StateLine } from './StateLine'

const takeBack = vi.hoisted(() => vi.fn())
vi.mock('../api/calls', () => ({ takeBack }))

const T0 = Date.parse('2026-12-10T08:00:00Z')

function message(author: Message['author'], delivery?: Partial<Said>): Message {
  return {
    id: 'm1', project: 'p1', place: { channel: { kind: 'intent', id: 'i1' }, root: null }, author, kind: 'text', text: 'x', long: false,
    record: null, recipient: 'teamlead', created_at: '2026-12-10T08:00:00Z', pos: 1, replies: null, replies_shown: null, draft: null, attachments: [],
    delivery: delivery && { kind: 'message', agent: 'a1', word: 'not_delivered', reason: null, beside: null, since: null, take_back: null, ...delivery },
  }
}
const user = { kind: 'user' as const }
const agent = { kind: 'agent' as const, agent: 'a2' }

/** The line's text and its state, as drawn. */
function line(m: Message): { text: string; state: string | null; quiet: boolean; html: string } | null {
  const html = renderToStaticMarkup(<StateLine m={m} />)
  if (html === '') return null
  const host = document.createElement('div')
  host.innerHTML = html
  const el = host.firstElementChild!
  return { text: el.textContent!, state: el.getAttribute('data-state'), quiet: el.hasAttribute('data-quiet'), html }
}

afterEach(() => vi.useRealTimers())

describe("section 9's words, row by row", () => {
  it('not delivered: its place and its wait, a hollow dot', () => {
    vi.useFakeTimers({ now: T0 + 3 * 60_000 })
    const l = line(message(user, { word: 'not_delivered', beside: { kind: 'place', place: 2 }, since: '2026-12-10T08:00:00Z' }))!
    expect(l.text).toBe('not delivered · 2nd in line · 3m')
    expect(l.html).toContain('said-dot-waiting')
    expect(l.html).toContain('text-ink-2')
  })

  it("not delivered: the agent's state first when it is not running, then that its harness cannot be used", () => {
    // An answer has no place in line: with its agent in reach it is on its way, which is no failure.
    const answer = (beside: Said['beside']) => line(message(user, { kind: 'answer', word: 'not_delivered', beside }))!.text
    expect(answer(null)).toBe('on its way…')
    expect(answer({ kind: 'agent', state: 'stopped', started: true })).toBe('not delivered · stopped')
    const away: Said['beside'][] = [
      { kind: 'agent', state: 'closed', started: true }, { kind: 'agent', state: 'lost', started: true }, { kind: 'agent', state: 'closed', started: false },
      { kind: 'machine_removed', machine: 'desk' }, { kind: 'machine_cut_off', machine: 'desk' }, { kind: 'unusable', reason: 'quota', since_ms: T0 },
    ]
    for (const beside of away) expect(answer(beside), JSON.stringify(beside)).toMatch(/^not delivered · /)
    expect(line(message(user, { word: 'not_delivered', beside: { kind: 'agent', state: 'stopped', started: true } }))!.text).toBe('not delivered · stopped')
    expect(line(message(user, { word: 'not_delivered', beside: { kind: 'agent', state: 'closed', started: true } }))!.text).toBe('not delivered · the agent is closed')
    // A role never started: its start number 0, no state word.
    expect(line(message(user, { word: 'not_delivered', beside: { kind: 'agent', state: 'closed', started: false } }))!.text).toBe('not delivered · start number 0')
    const t = line(message(user, { word: 'not_delivered', beside: { kind: 'unusable', reason: 'quota', since_ms: T0 } }))!.text
    expect(t).toMatch(/^not delivered · its harness cannot be used: quota, since .+/)
  })

  it('keeps the hollow dot and warns only when the recipient cannot be reached or used', () => {
    const check = (beside: Said['beside'], warn: boolean) => {
      const userLine = line(message(user, { beside, take_back: 'asked' }))!
      expect(userLine.html, JSON.stringify(beside)).toContain(warn ? 'text-hold-ink' : 'text-ink-2')
      expect(userLine.html).toContain('said-dot-waiting')
      expect(line(message(agent, { beside }))!.html).toContain('text-2xs text-ink-2')
    }
    check(null, false)
    check({ kind: 'place', place: 2 }, false)
    check({ kind: 'machine_removed', machine: 'desk' }, true)
    check({ kind: 'machine_cut_off', machine: 'desk' }, true)
    for (const state of ['starting', 'idle', 'working', 'blocked'] as const) check({ kind: 'agent', state, started: true }, false)
    for (const state of ['lost', 'stopped', 'closed'] as const) check({ kind: 'agent', state, started: true }, true)
    check({ kind: 'agent', state: 'starting', started: false }, true)
    for (const reason of ['quota', 'sign_in', 'other']) check({ kind: 'unusable', reason, since_ms: T0 }, true)
  })

  it('names the machine that is cut off, waiting and in progress', () => {
    vi.useFakeTimers({ now: T0 + 2 * 60_000 })
    const beside = { kind: 'machine_cut_off' as const, machine: 'desk\u202emini' }
    expect(line(message(user, { beside }))!.text).toBe('not delivered · desk⟨U+202E⟩mini cut off')
    expect(line(message(user, { word: 'in_progress', since: '2026-12-10T08:00:00Z', beside }))!.text).toBe('in progress · 2m · desk⟨U+202E⟩mini cut off')
  })

  it('not delivered, ended: the reason, a crossed dot', () => {
    for (const [reason, words] of [
      ['turn_ended', 'not delivered: that turn has ended'],
      ['request_ended', 'not delivered: the request has ended'],
      ['not_visible', "not delivered: it sees only its review's thread"],
      ['cannot_read', "not delivered: the agent's machine cannot read this request"],
    ]) {
      const l = line(message(user, { word: 'not_delivered_ended', reason }))!
      expect(l.text).toBe(words)
      expect(l.html).toContain('said-dot-ended')
    }
  })

  it('in progress: amber, a moving dot, and how long', () => {
    vi.useFakeTimers({ now: T0 + 2 * 60_000 })
    const l = line(message(user, { word: 'in_progress', since: '2026-12-10T08:00:00Z' }))!
    expect(l.text).toBe('in progress · 2m')
    expect(l.html).toContain('said-dot-progress')
    expect(l.html).toContain('text-amber-ink')
    expect(line(message(user, { word: 'in_progress', since: '2026-12-10T08:00:00Z', beside: { kind: 'agent', state: 'lost', started: true } }))!.text).toBe('in progress · 2m · its sidecar does not answer')
  })

  it('took effect: water', () => {
    const l = line(message(user, { word: 'took_effect' }))!
    expect(l.text).toBe('took effect')
    expect(l.html).toContain('text-water-ink')
  })

  it('did not take effect: the reason, neutral', () => {
    expect(line(message(user, { word: 'did_not_take_effect', reason: 'refused' }))!.text).toBe('did not take effect: the harness refused it')
    expect(line(message(user, { word: 'did_not_take_effect', reason: 'no_output' }))!.text).toBe('did not take effect: the turn ended with no output')
  })

  it("a reason this build does not know is shown as it came, after the words", () => {
    expect(line(message(user, { word: 'not_delivered_ended', reason: 'new_reason' }))!.text).toBe('not delivered: new_reason')
  })

  it("cannot be confirmed: orange, the agent's present state, and a link to its output", () => {
    const l = line(message(user, { word: 'cannot_be_confirmed', beside: { kind: 'agent', state: 'idle', started: true }, since: '2026-12-10T08:00:00Z' }))!
    expect(l.text).toBe('cannot be confirmed · idleits output since')
    expect(l.html).toContain('text-hold-ink')
    expect(l.html).toContain('<button')
  })

  it('taken back: struck through', () => {
    const l = line(message(user, { word: 'taken_back' }))!
    expect(l.text).toBe('taken back')
    expect(l.html).toContain('line-through')
  })
})

describe('where a state line is drawn (7.1)', () => {
  it("the user's own message: always, in full", () => {
    for (const word of ['not_delivered', 'took_effect', 'taken_back'] as const) {
      expect(form(message(user, { word }))).toBe('full')
      expect(line(message(user, { word }))!.quiet).toBe(false)
    }
  })

  it("an agent's message to an agent: quiet, while not ended or ended in a failure; nothing once it took effect", () => {
    for (const word of ['not_delivered', 'in_progress', 'not_delivered_ended', 'did_not_take_effect', 'cannot_be_confirmed'] as const) {
      const l = line(message(agent, { word, reason: word.endsWith('ended') ? 'turn_ended' : word === 'did_not_take_effect' ? 'refused' : null }))!
      expect(l.quiet, word).toBe(true)
      expect(l.html).toContain('text-2xs text-ink-2')
    }
    expect(line(message(agent, { word: 'took_effect' }))).toBeNull()
    expect(line(message({ kind: 'system' }, { word: 'took_effect' }))).toBeNull()
  })

  it('a message with no delivery (to the user, or a reader R24 does not allow) has none', () => {
    expect(line(message(user))).toBeNull()
    expect(line(message(agent))).toBeNull()
  })
})

describe('take back (W25, 7.1)', () => {
  const waiting = (take_back: Said['take_back'], author: Message['author'] = user) => message(author, { word: 'not_delivered', beside: { kind: 'place', place: 1 }, take_back })

  it("offered on the user's own waiting message; one press at a time, its refusal shown in place", async () => {
    let answer!: (v: unknown) => void
    takeBack.mockReset().mockReturnValueOnce(new Promise(r => (answer = r))).mockRejectedValueOnce(new Refused(409, { code: 'chat.not_waiting', message: 'it is no longer waiting' } as never))
    const host = document.createElement('div')
    const root = createRoot(host)
    act(() => root.render(<StateLine m={waiting('offered')} />))
    const button = host.querySelector('[data-take-back="offered"]') as HTMLButtonElement
    expect(button.textContent).toBe('take back')
    await act(async () => button.click())
    expect(button.disabled).toBe(true)
    await act(async () => button.click())
    expect(takeBack).toHaveBeenCalledTimes(1)
    await act(async () => answer({}))
    await act(async () => button.click())
    expect(takeBack.mock.calls).toEqual([['m1'], ['m1']])
    expect(host.querySelector('[role="alert"]')!.textContent).toContain('it is no longer waiting')
    act(() => root.unmount())
  })

  it('then "take-back asked" until the row ends; "came too late" beside its own state', () => {
    expect(line(waiting('asked'))!.text).toBe('not delivered · 1st in line· take-back asked')
    expect(line(message(user, { word: 'took_effect', take_back: 'too_late' }))!.text).toBe('took effect· came too late')
  })

  it("never on another's message, nor in the quiet form", () => {
    expect(line(waiting(null, agent))!.html).not.toContain('take back')
    expect(line(waiting('offered', agent))!.html).not.toContain('data-take-back')
  })
})

describe('the one timer of shown times (21.4)', () => {
  it('runs only while something shows a time, and never while the page is hidden', async () => {
    // The page's timers, counted: the clock's is the only one here.
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    const ticking = () => vi.getTimerCount() > 0
    const { act } = await import('react')
    const { createRoot } = await import('react-dom/client')
    function Shows({ on }: { on: boolean }) {
      useMinute(on)
      return null
    }
    const host = document.createElement('div')
    const root = createRoot(host)
    act(() => root.render(<Shows on={false} />))
    expect(ticking()).toBe(false)
    act(() => root.render(<Shows on />))
    expect(ticking()).toBe(true)
    Object.defineProperty(document, 'visibilityState', { value: 'hidden', configurable: true })
    document.dispatchEvent(new Event('visibilitychange'))
    expect(ticking()).toBe(false)
    Object.defineProperty(document, 'visibilityState', { value: 'visible', configurable: true })
    document.dispatchEvent(new Event('visibilitychange'))
    expect(ticking()).toBe(true)
    act(() => root.unmount())
    expect(ticking()).toBe(false)
    vi.useRealTimers()
  })
})
