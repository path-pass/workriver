// The order "Next" goes by (page.md 5.4, "After the answer"), its table row by row: which one comes
// after the page that is open, what is passed over and when it counts again, and what the list shows.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import type { AllNeeds } from '../attention/shared'
import { Outboxes, OutboxesContext, type Outgoing } from '../chat/outbox'
import { Refused, Unreachable } from '../api/client'
import type { Answers } from '../intents/detail/answers'
import { useOrder, type Order } from './order'
;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const at = (m: number) => new Date(m * 60_000).toISOString()
const gate = (task: string, m: number) => ({ task, title: `gate ${task}`, since: at(m) })
const question = (message: string, m: number) => ({ message, title: `question ${message}`, since: at(m) })
const approval = (card: string, m: number, answering = false) => ({ approval: { id: `of-${card}`, card }, answering, since: at(m) })
const rules = (message: string, m: number) => ({ message, audience: 'leads', since: at(m) })
const message = (id: string, record: object | null = null) => ({ id, project: 'p', text: `message ${id}`, record, created_at: at(99), place: { channel: { kind: 'project', id: 'p' }, root: null } })
const needs = (o: object = {}) => ({ project_titles: {}, names: {}, approvals: [], gates: [], questions: [], rules: [], stopped: [], leads: [], managers: [], findings: [], sign_in: [], quota: [], cut_off: [], messages: [], ...o }) as unknown as AllNeeds

let host: HTMLDivElement, root: Root, order: Order, outboxes: Outboxes
/** Ends the post that is on its way: written, or with its error. */
let ends: (error?: unknown) => void
beforeEach(() => {
  outboxes = new Outboxes(() => new Promise((ok, no) => (ends = e => (e === undefined ? ok('written') : no(e)))))
  host = document.createElement('div')
  root = createRoot(host)
})
afterEach(() => act(() => root.unmount()))

type Sent = Record<string, { delivery: { step: string } }>
function Probe({ n, sent, drafts, of }: { n?: AllNeeds; sent: Sent; drafts: string[]; of?: string }) {
  order = useOrder(n, { sent, drafts: new Map(drafts.map(t => [t, {}])) } as unknown as Answers, of)
  return null
}
const draw = (n: AllNeeds | undefined, of?: string, sent: Sent = {}, drafts: string[] = []) => act(() => root.render(<OutboxesContext.Provider value={outboxes}><Probe n={n} of={of} sent={sent} drafts={drafts} /></OutboxesContext.Provider>))
/** Answers a question's card, as the card does: under its id, and its opening after the first. */
const answers = (draft: string) => act(async () => outboxes.of({ project: 'p', root: draft }).add({ draft, byReceipt: () => {}, message: {}, post: async () => ({}) } as unknown as Outgoing))
const ended = (error?: unknown) => act(async () => ends(error))
const held = (task: string, step = 'pending') => ({ [task]: { delivery: { step } } })
/** What "Next" leads to, by its row's key; none: no button. */
const next = () => order.next?.key
const listed = () => order.shown.map(l => l.row.key + (l.settled ? ' settled' : ''))

describe('which one comes next', () => {
  const four = needs({ gates: [gate('g1', 1), gate('g2', 2), gate('g3', 3)], questions: [question('q', 4)] })

  it('while what the page is of waits still: none', () => {
    draw(undefined, 'g1')
    expect(next()).toBeUndefined()
    draw(four, 'g1')
    expect(next()).toBeUndefined()
    draw(four)
    expect(next()).toBeUndefined()
  })

  it('the first after this one; after the last, from the top', async () => {
    draw(four, 'g2', held('g2'))
    expect(next()).toBe('gate:g3')
    draw(four, 'q', held('g2'))
    await answers('q')
    expect(next()).toBe('gate:g1')
  })

  it.each([['is on its way', undefined], ['could not be sent yet', new Unreachable('no answer')]])('a question whose answer %s is passed over, wherever its page is; refused, it counts again', async (_, error) => {
    draw(four, 'g3', held('g3'))
    await answers('q:2')
    if (error) await ended(error)
    expect(next()).toBe('gate:g1')
    expect(order.quiet(order.shown[3]!.row)).toBe(true)
    outboxes.release()
    await act(async () => {})
    await ended(new Refused(400, { kind: 'invalid', code: 'chat.text', message: 'no' } as never))
    expect(next()).toBe('message:q')
    expect(order.quiet(order.shown[3]!.row)).toBe(false)
  })

  it.each(['pending', 'sending', 'unknown', 'recorded'])('a gate whose answer from here is %s is passed over', step => {
    draw(four, 'g1', { ...held('g1'), ...held('g2', step) })
    expect(next()).toBe('gate:g3')
    expect([order.quiet(order.shown[1]!.row), order.quiet(order.shown[2]!.row)]).toEqual([true, false])
  })

  it.each([
    ['taken back', {}, []],
    ['refused', held('g2', 'failed'), ['g2']],
    ['recorded, and not accepted: what was written is still there', held('g2', 'recorded'), ['g2']],
  ])('it counts again: %s', (_, sent, drafts) => {
    draw(four, 'g1', { ...held('g1'), ...held('g2') }, ['g1', 'g2'])
    expect(next()).toBe('gate:g3')
    draw(four, 'g1', { ...held('g1'), ...sent }, ['g1', ...drafts])
    expect(next()).toBe('gate:g2')
    expect(order.quiet(order.shown[1]!.row)).toBe(false)
  })

  it('a question, an approval or a change of the rules that was answered here is passed over until that is read; opened again it counts again', () => {
    const all = needs({ approvals: [approval('a', 1)], questions: [question('q', 2)], rules: [rules('v', 3)], gates: [gate('g', 4)] })
    draw(all, 'g', held('g'))
    expect(next()).toBe('approval:of-a')
    act(() => order.mark('a', true))
    expect(next()).toBe('message:q')
    act(() => order.mark('q', true))
    expect(next()).toBe('message:v')
    act(() => order.mark('v', true))
    expect(next()).toBeUndefined()
    act(() => order.mark('v', false))
    expect(next()).toBe('message:v')
    draw(needs({ ...all, questions: [] }), 'g', held('g'))
    draw(all, 'g', held('g'))
    expect(next()).toBe('message:q')
  })

  it('an approval whose answer is on its way, from any window, is passed over; once that failed it counts again', () => {
    const of = (answering: boolean) => needs({ approvals: [approval('a', 1, answering)], gates: [gate('g', 4), gate('g2', 5)] })
    draw(of(true), 'g2', held('g2'))
    expect(next()).toBe('gate:g')
    act(() => order.mark('a', true))
    draw(of(false), 'g2', held('g2'))
    expect(next()).toBe('approval:of-a')
  })

  it('what is answered elsewhere, or has no page to answer on, is passed over', () => {
    draw(needs({
      stopped: [{ task: 's', since_ms: 0 }], gates: [gate('g', 1)], findings: [{ task: 'f', open: [1, 0, 0], since: at(1) }],
      messages: [message('suggested', { kind: 'schedule_suggestion', id: 's1' }), message('merged', { kind: 'found_merged' })],
    }), 'g', held('g'))
    expect(next()).toBeUndefined()
  })

  it('only messages left: the next to read; something to answer goes before them', () => {
    const one = needs({ gates: [gate('g', 1)], messages: [message('m1'), message('m2')] })
    draw(one, 'g', held('g'))
    expect(next()).toBe('message:m1')
    draw(needs({ ...one, gates: [gate('g', 1), gate('g2', 0)] }), 'g', held('g'))
    expect(next()).toBe('gate:g2')
  })

  it('nothing left: none; a page whose row is gone: the first of the list', () => {
    draw(needs({ gates: [gate('g', 1)] }), 'g', held('g'))
    expect(next()).toBeUndefined()
    draw(four, 'long gone')
    expect(next()).toBe('gate:g1')
  })

  it('settled elsewhere while it was the next: the one after it', () => {
    draw(four, 'g1', held('g1'))
    expect(next()).toBe('gate:g2')
    draw(needs({ ...four, gates: [gate('g1', 1), gate('g3', 3)] }), 'g1', held('g1'))
    expect(next()).toBe('gate:g3')
  })
})

describe('what came since the list was opened', () => {
  const before = needs({ gates: [gate('g1', 1), gate('g4', 4)] })
  const after = needs({ gates: [gate('g1', 1), gate('g2', 2), gate('g3', 3), gate('g4', 4)] })

  it('is in its place for "Next", and not in the list until its page is opened; what came beside it waits on', () => {
    draw(before, 'g1', held('g1'))
    draw(after, 'g1', held('g1'))
    expect(next()).toBe('gate:g2')
    expect([listed(), order.came]).toEqual([['gate:g1', 'gate:g4'], 2])
    draw(after, 'g3', held('g1'))
    expect([listed(), order.came]).toEqual([['gate:g1', 'gate:g3', 'gate:g4'], 1])
    // In the list now, it keeps its place there.
    draw(needs({ gates: [gate('g1', 1), gate('g2', 2), gate('g4', 4)] }), 'g3')
    expect([listed(), next()]).toEqual([['gate:g1', 'gate:g3 settled', 'gate:g4'], 'gate:g4'])
  })

  it('is all there once the list is opened again, and what was settled is gone', () => {
    draw(before)
    draw(needs({ gates: [gate('g2', 2), gate('g4', 4)] }))
    expect(listed()).toEqual(['gate:g1 settled', 'gate:g4'])
    act(() => order.again())
    expect([listed(), order.came]).toEqual([['gate:g2', 'gate:g4'], 0])
  })
})
