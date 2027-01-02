// A project's schedules, their form (page.md 6.1, W42) and what the manager suggests (W44): what a
// row says, what may be pressed and when, when the first run is asked for, where a refusal stands,
// and what is drawn of a suggestion and of what became of it.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import i18n from 'i18next'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import type { ProjectSchedules, Rules, Said, Schedule } from '../api/wire'
import { Refused } from '../api/client'
import { Live } from '../api/live'
import type { Notice } from '../api/stream'
import { LiveContext } from '../api/useLive'
import { RulesContext } from './rules'
import { mostRuns, useSchedules } from './schedule'
import { Schedules } from './Schedules'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const NOW = vi.hoisted(() => {
  // The page's clock reads the time as it is loaded: this one's from there on, not the day's the test runs on.
  const now = Date.parse('2027-01-02T07:30:00Z')
  vi.setSystemTime(now)
  return now
})
const svc = vi.hoisted(() => {
  const svc = {
    list: null as unknown as ProjectSchedules,
    posts: [] as [string, ...unknown[]][],
    refuse: null as unknown,
    asked: [] as string[],
    first: 0,
    firstRefused: null as unknown,
    /** Each schedule by its id, as it is read alone. */
    one: {} as Record<string, unknown>,
    post: (name: string) => async (...args: unknown[]) => {
      svc.posts.push([name, ...args])
      if (svc.refuse !== null) throw svc.refuse
      return svc.list
    },
  }
  return svc
})
vi.mock('../api/calls', () => ({
  schedules: async () => svc.list,
  schedule: async (_: string, id: string) => svc.one[id],
  liveAgents: async () => [{ id: 'mgr', name: 'har\u202Ebor' }],
  firstRun: async (_: string, at: string, zone: string) => {
    svc.asked.push(`${at} ${zone}`)
    if (svc.firstRefused !== null) throw svc.firstRefused
    return { at_ms: svc.first }
  },
  makeSchedule: svc.post('make'),
  editSchedule: svc.post('edit'),
  runSchedule: svc.post('run'),
  setSchedule: svc.post('set'),
}))

const said = (over: Partial<Said> = {}): Said => ({ kind: 'message', agent: 'mgr', word: 'took_effect', reason: null, beside: null, since: null, take_back: null, ...over }) as Said
const ran = (message: string, over: Partial<Said> = {}) => ({ message, sent_at: '2027-01-02T07:00:00Z', said: said(over) })
const schedule = (id: string, over: Partial<Schedule> = {}): Schedule => ({ id, text: `do ${id}\nand more`, rule: { kind: 'every', minutes: 60 }, state: 'active', next_at_ms: NOW + 1_800_000, last: null, suggested: null, ...over })
const list = (...items: Schedule[]): ProjectSchedules => ({ items, waiting: [], most: 8192 })
const suggested = (id: string, over: Partial<Schedule> = {}) => schedule(id, { state: 'proposed', next_at_ms: null, suggested: { agent: 'mgr', message: `m-${id}` }, ...over })
const waiting = (...waiting: Schedule[]): ProjectSchedules => ({ ...list(), waiting })
const rules = (leads: string, manager: string) => ([['everyone', ''], ['leads', leads], ['manager', manager]] as const).map(([audience, text]) => ({ audience, text, version: 1, since: null, suggestion: null }) as Rules)
const refused = (code: string, message = code) => new Refused(400, { kind: 'invalid', code, params: {}, message })

let root: Root, host: HTMLDivElement, live: Live
const opened: string[] = []
beforeEach(async () => {
  vi.useFakeTimers({ now: NOW })
  // Shown again, the page reads the time anew: a test does not begin where the last one ended.
  document.dispatchEvent(new Event('visibilitychange'))
  Object.assign(svc, { list: list(), posts: [], refuse: null, asked: [], first: NOW + 86_400_000, firstRefused: null, one: {} })
  opened.length = 0
  live = new Live({ hidden: () => false }, () => 0)
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  await i18n.changeLanguage('en')
})
afterEach(() => {
  act(() => root.unmount())
  document.body.innerHTML = ''
  vi.useRealTimers()
})

const settle = (ms = 0) => act(async () => { await vi.advanceTimersByTimeAsync(ms) })
const Page = ({ at }: { at?: string }) => <Schedules project="p" live={useSchedules('p', true)} at={at} />
const show = async (r = rules('a', 'b'), at?: string) => {
  const place = { open: (_: string, a?: string) => void opened.push(a!), ask: () => () => {}, project: 'p', rules: { items: r, most: 1 } }
  await act(async () => root.render(
    <LiveContext.Provider value={live}><TooltipProvider><RulesContext.Provider value={place}><Page at={at} /></RulesContext.Provider></TooltipProvider></LiveContext.Provider>,
  ))
  await settle()
}
/** Another read, as after a notice. */
const reread = async (l: ProjectSchedules) => {
  svc.list = l
  await act(async () => live.notice({ kinds: ['projects'] } as Notice))
  await settle(1000)
}
const row = (id: string) => host.querySelector<HTMLElement>(`[data-schedule="${id}"]`)!
/** A button by its words: what is drawn unseen beside them is not its name. */
const button = (name: string, within: ParentNode = document) =>
  [...within.querySelectorAll('button')].find(b => (b.getAttribute('aria-label') ?? [...b.childNodes].filter(n => !(n instanceof HTMLElement && n.classList.contains('invisible'))).map(n => n.textContent).join('')) === name)!
const press = async (b: HTMLElement) => {
  expect(b).toBeDefined()
  await act(async () => b.click())
  await settle()
}
const write = async (el: HTMLInputElement | HTMLTextAreaElement, v: string) => {
  const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement : HTMLInputElement
  await act(async () => {
    Object.getOwnPropertyDescriptor(proto.prototype, 'value')!.set!.call(el, v)
    el.dispatchEvent(new Event('input', { bubbles: true }))
  })
  await settle()
}
const change = async (id: string) => {
  await press(button(`Actions of do ${id}`))
  await press(button('Change'))
}
const comesTo = () => host.querySelector('[data-comes-to]')!.textContent

describe('a row', () => {
  it('says its text’s first line, its rule, when it is due and how its last run ended; a bad end stands out', async () => {
    svc.list = list(
      schedule('a', { text: '\n  \nread the \u202Eissues\nthen', rule: { kind: 'daily', at: '08:00', zone: 'Etc/GMT+4' } }),
      schedule('b', { last: ran('m1', { word: 'did_not_take_effect', reason: 'no_output' }) }),
      schedule('c', { state: 'paused', next_at_ms: null, last: ran('m2', { word: 'not_delivered', take_back: 'asked' }) }),
      schedule('d', { next_at_ms: NOW - 1000, last: ran('m3', { word: 'in_progress' }) }),
    )
    await show()
    expect(row('a').textContent).toContain('read the ⟨U+202E⟩issues')
    expect(row('a').textContent).not.toContain('then')
    expect(row('a').textContent).toContain('Daily at 08:00 (Etc/GMT+4)')
    expect(row('a').textContent).toContain('Not run yet')
    const bad = [...row('b').querySelectorAll('button')].find(b => b.textContent.startsWith('Last:'))!
    expect(bad.textContent).toContain('did not take effect: the turn ended with no output')
    expect(bad.className).toContain('text-hold-ink')
    expect(row('b').textContent).toContain('Next: ')
    expect(row('c').textContent).toContain('Paused')
    expect(row('c').textContent).toContain('not delivered · take-back asked')
    expect(row('c').innerHTML).not.toContain('text-hold-ink')
    expect(row('d').textContent).toContain('Due, waits for the last run')
  })

  it('says each interval in each language', async () => {
    const every = [30, 60, 210, 1440]
    svc.list = list(...every.map(m => schedule(String(m), { rule: { kind: 'every', minutes: m } })))
    await show()
    const says = () => every.map(m => row(String(m)).querySelector('[data-rule]')!.textContent)
    expect(says()).toEqual(['Every 0.5 hours', 'Every hour', 'Every 3.5 hours', 'Every 24 hours'])
    await act(async () => void (await i18n.changeLanguage('zh-CN')))
    expect(says()).toEqual(['每 0.5 小时', '每 1 小时', '每 3.5 小时', '每 24 小时'])
    await act(async () => void (await i18n.changeLanguage('ja')))
    expect(says()).toEqual(['0.5 時間ごと', '1 時間ごと', '3.5 時間ごと', '24 時間ごと'])
    expect(every.map(mostRuns)).toEqual([48, 24, 7, 1])
  })

  it('runs now once for a press: off for a while, also when another last run is read meanwhile', async () => {
    svc.list = list(schedule('a', { last: ran('m1') }))
    await show()
    const run = () => button('Run now', row('a'))
    await press(run())
    expect(svc.posts).toEqual([['run', 'a', 'm1']])
    expect(run().disabled).toBe(true)
    await reread(list(schedule('a', { last: ran('m2', { word: 'in_progress' }) })))
    expect(row('a').textContent).toContain('in progress')
    await reread(list(schedule('a', { last: ran('m3') })))
    expect(run().disabled).toBe(true)
    await settle(3000)
    expect(run().disabled).toBe(false)
    await press(run())
    expect(svc.posts[1]).toEqual(['run', 'a', 'm3'])
  })

  it('does not offer a run while one has not ended, nor while it is paused', async () => {
    svc.list = list(schedule('a', { last: ran('m', { word: 'not_delivered' }) }), schedule('b', { last: ran('m', { word: 'in_progress' }) }), schedule('c', { state: 'paused', next_at_ms: null }))
    await show()
    for (const id of ['a', 'b', 'c']) expect(button('Run now', row(id)).disabled, id).toBe(true)
  })

  it('pauses and resumes at one place, and a refusal stands in the row', async () => {
    svc.list = list(schedule('a'), schedule('b'))
    await show()
    const paused = list(schedule('a', { state: 'paused', next_at_ms: null }), schedule('b'))
    svc.list = paused
    await press(button('Pause', row('a')))
    expect(svc.posts).toEqual([['set', 'a', 'pause']])
    expect(button('Resume', row('a'))).toBeDefined()
    svc.refuse = refused('projects.schedule_ended')
    await press(button('Resume', row('a')))
    expect(row('a').querySelector('[role=alert]')!.textContent).toContain('This scheduled instruction was deleted.')
    expect(row('b').querySelector('[role=alert]')).toBeNull()
  })

  it('is deleted after its one question, which says what goes on', async () => {
    svc.list = list(schedule('a', { last: ran('m', { word: 'in_progress' }) }), schedule('b'))
    await show()
    await press(button('Actions of do a'))
    await press(button('Delete'))
    const dialog = document.querySelector('[role=dialog]')!
    expect(dialog.textContent).toContain('do a')
    expect(dialog.textContent).toContain('Work from earlier runs goes on.')
    expect(dialog.textContent).toContain('The last run has not ended. It is asked back, but may still start.')
    svc.list = list(schedule('b'))
    await press(button('Delete', dialog))
    expect(svc.posts).toEqual([['set', 'a', 'delete']])
    expect(row('a')).toBeNull()
    expect(row('b')).not.toBeNull()
  })
})

it('moves no row for what another page did: one made waits to be asked for, one deleted says so', async () => {
  svc.list = list(schedule('a'), schedule('b'))
  await show()
  await reread(list(schedule('b'), schedule('c')))
  expect([...host.querySelectorAll('[data-schedule]')].map(r => r.getAttribute('data-schedule'))).toEqual(['a', 'b'])
  expect(row('a').textContent).toContain('Deleted')
  expect(button('Run now', row('a')).disabled).toBe(true)
  await press(button('1 new'))
  expect([...host.querySelectorAll('[data-schedule]')].map(r => r.getAttribute('data-schedule'))).toEqual(['b', 'c'])
})

it('links to a text of the rules while it is empty', async () => {
  await show(rules('', 'b'))
  const [leads, manager] = [...host.querySelectorAll('button')].filter(b => b.textContent.endsWith(': empty.'))
  expect(leads!.textContent).toBe('Rules for running the work: empty.')
  expect(leads!.className).not.toContain('invisible')
  expect(manager!.className).toContain('invisible')
  await press(leads!)
  expect(opened).toEqual(['leads'])
})

describe('the form', () => {
  const add = async () => {
    await show()
    await press(button('Scheduled instruction'))
  }
  const area = () => host.querySelector('textarea')!
  const time = () => host.querySelector<HTMLInputElement>('input[type=time]')!
  const radio = (k: number) => host.querySelectorAll<HTMLElement>('[role=radio]')[k]!

  it('makes a daily one in the browser’s zone, with its first run, asked again once it is past', async () => {
    svc.first = NOW + 1_800_000
    await add()
    const zone = Intl.DateTimeFormat().resolvedOptions().timeZone
    expect(svc.asked).toEqual([`08:00 ${zone}`])
    const when = (ms: number) => new Intl.DateTimeFormat('en', { dateStyle: 'medium', timeStyle: 'short' }).format(ms)
    expect(comesTo()).toBe(`First run if you save now: ${when(NOW + 1_800_000)}`)
    svc.first = NOW + 86_400_000
    await settle(1_860_000)
    expect(svc.asked).toHaveLength(2)
    expect(comesTo()).toBe(`First run if you save now: ${when(NOW + 86_400_000)}`)

    await write(time(), '09:15')
    expect(svc.asked.at(-1)).toBe(`09:15 ${zone}`)
    await write(area(), 'look at the issues')
    svc.list = list(schedule('new'))
    await press(button('Save'))
    expect(svc.posts).toEqual([['make', 'p', { text: 'look at the issues', rule: { kind: 'daily', at: '09:15', zone } }]])
    expect(host.querySelector('form')).toBeNull()
    expect(row('new')).not.toBeNull()
  })

  it('shows no first run for an interval, but how often it can run', async () => {
    await add()
    svc.asked = []
    await press(radio(1))
    expect(comesTo()).toBe('Every hour, from when you saveUp to 24 regular runs in 24 hours, besides manual and made-up ones')
    expect(svc.asked).toEqual([])
  })

  it('a new text alone keeps the time; another rule says its first run; what is left alone stays as it is now', async () => {
    const daily = { kind: 'daily', at: '08:00', zone: 'Etc/GMT+4' } as const
    svc.list = list(schedule('a', { rule: daily, last: ran('m') }))
    await show()
    await change('a')
    expect(comesTo()).toContain('Next: ')
    expect(svc.asked).toEqual([])
    expect(host.querySelector('form')!.textContent).toContain('Work from earlier runs goes on.The next run uses the new text.')
    await write(area(), 'another text')
    // Changed in another page meanwhile, to a rule that this form leaves alone.
    await reread(list(schedule('a', { rule: { ...daily, at: '10:00' }, last: ran('m') })))
    expect(time().value).toBe('10:00')
    expect(area().value).toBe('another text')
    await write(time(), '11:00')
    expect(comesTo()).toContain('First run if you save now: ')
    expect(svc.asked).toEqual(['11:00 Etc/GMT+4'])
    await press(button('Save'))
    expect(svc.posts).toEqual([['edit', 'a', { text: 'another text', rule: { ...daily, at: '11:00' } }]])
  })

  it('a paused one says so, whatever its rule', async () => {
    svc.list = list(schedule('a', { state: 'paused', next_at_ms: null, rule: { kind: 'daily', at: '08:00', zone: 'UTC' } }))
    await show()
    await change('a')
    await write(time(), '09:00')
    expect(comesTo()).toBe('Paused')
    expect(svc.asked).toEqual([])
  })

  it('shows a refusal beside what it is of, until that is changed; any other by Save', async () => {
    await add()
    await write(area(), 'x')
    svc.refuse = refused('projects.schedule_too_long')
    await press(button('Save'))
    expect(area().closest('.flex-col')!.parentElement!.textContent).toContain('This instruction is too long')
    await write(area(), 'y')
    expect(host.querySelector('[role=alert]')).toBeNull()
    svc.refuse = refused('projects.not_open')
    await press(button('Save'))
    expect(host.querySelector('[role=alert]')!.textContent).toContain('This project is archived.')
    svc.firstRefused = refused('projects.schedule_zone')
    await write(time(), '09:00')
    expect(host.querySelector('[role=alert]')!.parentElement!.className).toContain('col-span-2')
  })
})

describe('a suggestion', () => {
  const box = (id: string) => host.querySelector<HTMLElement>(`[data-suggestion="${id}"]`)!
  const boxes = () => [...host.querySelectorAll('[data-suggestion]')].map(b => b.getAttribute('data-suggestion'))

  it('is read in order: whose words, the words whole with what hides in them, the rule and its first run, the answer', async () => {
    svc.list = waiting(suggested('a', { text: 'rm\u00a0-rf ©\u200d®\n\nlast line', rule: { kind: 'daily', at: '08:00', zone: 'Etc/GMT+4' } }), suggested('b', { rule: { kind: 'every', minutes: 210 } }))
    await show()
    const words = box('a').textContent
    const order = ['By har⟨U+202E⟩bor', 'rm⟨U+00A0⟩-rf ©⟨U+200D⟩®\n\nlast line', 'Daily at 08:00 (Etc/GMT+4)', 'First run if you accept now: ', 'Accept', 'Decline', 'Each run gives these words as your own order.'].map(w => words.indexOf(w))
    expect(order).toEqual([...order].sort((a, b) => a - b))
    expect(order[0]).toBe(0)
    expect(words).toContain('Waits for your answer')
    expect(svc.asked).toEqual(['08:00 Etc/GMT+4'])
    expect(box('b').textContent).toContain('Every 3.5 hours, from when you acceptUp to 7 regular runs in 24 hours')
    expect(box('b').textContent).not.toContain('First run')
  })

  it('that comes while the view is open is drawn when it is asked for', async () => {
    svc.list = waiting(suggested('a'))
    await show()
    await reread(waiting(suggested('a'), suggested('b')))
    expect(boxes()).toEqual(['a'])
    await press(button('1 new'))
    expect(boxes()).toEqual(['a', 'b'])
  })

  it('accepted here stays and says so, and is in the list; the second click of a double click answers nothing', async () => {
    svc.list = waiting(suggested('a'), suggested('b'))
    svc.one = { a: schedule('a') }
    await show(undefined, 'a')
    await act(async () => button('Accept', box('b')).dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 2 })))
    expect(svc.posts).toEqual([])
    svc.list = { ...list(schedule('a')), waiting: [suggested('b')] }
    await press(button('Accept', box('a')))
    expect(svc.posts).toEqual([['set', 'a', 'accept']])
    expect(boxes()).toEqual(['a', 'b'])
    expect(box('a').textContent).toContain('Accepted')
    expect(box('a').textContent).not.toContain('By har')
    expect(button('Accept', box('a')).disabled).toBe(true)
    expect(row('a').getAttribute('aria-current')).toBeNull()
  })

  it.each([['declined', 'Declined'], ['outdated', 'Replaced'], ['paused', 'Accepted'], ['deleted', 'Deleted']] as const)('answered elsewhere keeps its place: %s', async (state, word) => {
    svc.list = waiting(suggested('a'), suggested('b'))
    await show()
    svc.one = { a: suggested('a', { state }) }
    await reread(waiting(suggested('b')))
    expect(boxes()).toEqual(['a', 'b'])
    expect(box('a').querySelector('[role=status]')!.textContent).toBe(word)
    expect([button('Accept', box('a')), button('Decline', box('a'))].map(b => b.disabled)).toEqual([true, true])
    expect(box('b').querySelector('[role=status]')!.textContent).toBe('Waits for your answer')
  })

  it('a refused answer says why in its place', async () => {
    svc.list = waiting(suggested('a'))
    svc.refuse = refused('projects.schedule_answered')
    await show()
    await press(button('Decline', box('a')))
    expect(box('a').querySelector('[role=alert]')!.textContent).toContain('This suggestion was already answered.')
  })

  it('its card opens it by its id: declined, it is shown with no answer; accepted, it is the schedule’s row', async () => {
    svc.list = list(schedule('a'), schedule('b'))
    svc.one = { old: suggested('old', { state: 'declined', text: 'the old one' }) }
    await show(undefined, 'old')
    expect(box('old').textContent).toContain('the old one')
    expect(box('old').textContent).toContain('Declined')
    expect(button('Accept', box('old'))).toBeUndefined()
    await show(undefined, 'b')
    expect(boxes()).toEqual([])
    expect(row('b').className).toContain('picked')
    expect(document.activeElement).toBe(row('b'))
  })
})
