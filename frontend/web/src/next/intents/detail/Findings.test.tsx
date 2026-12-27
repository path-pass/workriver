// A review's findings, mounted: the reason of a decision, what became of each, where it led.
import { act, type ComponentProps, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import '@/i18n'
import '@/i18n/next'
import { Refused, Unreachable } from '../../api/client'
import type { Names } from '../../api/wire'
import { goToTask } from '../../app/route'
import { RefsContext } from '../../chat/refs'
import type { Finding, Task, Unit } from './types'
import { HOLD_MS } from './answers'
import { DecisionsContext, useDecisions, type Decisions } from './decisions'
import { Findings, useFindings } from './Findings'

const sent = vi.hoisted(() => ({ calls: [] as unknown[], fails: undefined as unknown, added: [] as unknown[], waits: undefined as Promise<void> | undefined, unread: false }))
vi.mock('../../api/conversation', () => ({ addToFinding: async (...a: unknown[]) => { sent.added.push(a); await sent.waits; return sent.unread ? { written: { finding: a[0], note_made: 'n9' }, not_read: { code: 'x', message: 'no', params: {} } } : { note_made: 'n9' } }, decideFinding: async (...a: unknown[]) => { sent.calls.push(a); await sent.waits; if (sent.fails !== undefined) throw sent.fails } }))

declare global { var IS_REACT_ACT_ENVIRONMENT: boolean }
globalThis.IS_REACT_ACT_ENVIRONMENT = true

const finding = (o: Partial<Finding> = {}): Finding => ({ id: 'f1', name: 'P2-1', severity: 'P2', problem: 'Expired tokens still work', impact: 'Anyone gets in', evidence: ['auth.rs:41', 'session.rs'], state: 'open', leadsTo: [], ...o })
const task = (id: string, o: Partial<Task> = {}): Task => ({
  id, kind: 'implement', its: { kind: 'implement' }, state: 'done', name: `i14#${id}`, title: `task ${id}`, agent: null, after: [],
  input: { text: '', causes: [], notes: [] }, output: { evidence: [] }, ...o,
})
const review = (...findings: Finding[]) => task('2', { kind: 'review', its: { kind: 'review', subkind: 'code-review' }, title: 'Review tokens', output: { findings, evidence: [] } })

let root: Root
let host: HTMLDivElement
const onPick = vi.fn()
const scrolled = vi.fn()
beforeEach(() => {
  host = document.createElement('div'); document.body.append(host); root = createRoot(host)
  Element.prototype.scrollIntoView = scrolled
  onPick.mockClear(); scrolled.mockClear()
})
afterEach(() => { act(() => root.unmount()); host.remove() })

const show = (n: Task, { others = [] as Task[], lead = 'lead-14' as string | null, picked = undefined as string | undefined, names = undefined as Names | undefined, read = true, yours = undefined as Unit['yours'] } = {}) => act(() => root.render(
  <TooltipProvider>
    <RefsContext.Provider value={{ project: 'p', names, agents: undefined }}>
      <Held><Drawn key={n.id} unit={{ id: 'u1', project: 'p', tasks: [n, ...others], read, yours, late: {} } satisfies Unit} n={n} finding={picked} lead={lead ?? undefined} onPick={onPick} /></Held>
    </RefsContext.Provider>
  </TooltipProvider>,
))
const Drawn = (p: Omit<ComponentProps<typeof Findings>, 'shown'>) => {
  const found = useFindings(p.n, p.finding)
  return <>{found.came}<div data-above="">{found.above.note}{found.above.files?.map(f => f.name)}</div><Findings {...p} shown={found} none="none left" /></>
}
let decisions: Decisions
const Held = ({ children }: { children: ReactNode }) => <DecisionsContext.Provider value={(decisions = useDecisions())}>{children}</DecisionsContext.Provider>
const button = (name: string) => [...host.querySelectorAll('button')].find(b => (b.getAttribute('aria-label') ?? b.textContent) === name)!
const click = (e: Element) => act(() => (e as HTMLElement).click())
const row = (id = 'f1') => host.querySelector(`[data-finding="${id}"]`)!
const became = (id = 'f1') => row(id).querySelector('[data-became]')!

describe('a finding decided by the teamlead', () => {
  it('shows the reason in its details without a delivery record', () => {
    show(review(finding({ state: 'accepted', note: 'Expired tokens can be reused' })))
    expect(host.textContent).not.toContain('Expired tokens can be reused')
    click(button('Details of P2-1'))
    expect(host.textContent).toContain('Note: Expired tokens can be reused')
    click(button('Details of P2-1'))
    expect(host.textContent).not.toContain('Expired tokens can be reused')
  })
})

describe('what it says besides the problem', () => {
  const at = '2026-12-20T10:00:00Z'
  it('in its details, in the present order: the suggestion, what is left, where, what was added, the decision', () => {
    show(review(finding({ recommendation: { decision: 'accept', reason: 'One line fixes it' }, notes: [{ id: 'n1', by: 'rev', at, text: 'An expired one too' }, { id: 'n2', by: 'lead-14', at, text: 'And a revoked one' }], note: 'Use a set' })))
    expect(row().textContent).not.toContain('Anyone gets in')
    click(button('Details of P2-1'))
    const said = ['Suggests accept: One line fixes it', 'If left alone: Anyone gets in', 'Where: auth.rs:41, session.rs', 'rev added', 'An expired one too', 'lead-14 added', 'And a revoked one', 'Note: Use a set'].map(x => row().textContent!.lastIndexOf(x))
    expect(said).toEqual([...said].sort((a, b) => a - b))
    expect(Math.min(...said)).toBeGreaterThan(0)
  })

  it("the user adds to one, whatever was decided: sent as written, drawn at once when it is read; another's waits", async () => {
    const f = finding({ state: 'rejected' })
    show(review(f))
    click(button('Details of P2-1'))
    click(button('Add to this finding…'))
    const e = row().querySelector('form textarea')!
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(e, 'With an empty list too')
      e.dispatchEvent(new Event('input', { bubbles: true }))
    })
    await act(async () => button('Add').click())
    expect(sent.added).toEqual([['f1', 'With an empty list too', []]])
    const other = { id: 'n1', by: 'rev', at, text: 'theirs' }
    show(review({ ...f, notes: [other] }))
    expect(row().querySelector('li')).toBeNull()
    show(review({ ...f, notes: [other, { id: 'n9', by: 'user', you: true, at, text: 'With an empty list too' }] }))
    expect([...row().querySelectorAll('li')].map(l => l.textContent)).toEqual([expect.stringMatching(/^R.*rev added/), expect.stringMatching(/^You added · .*With an empty list too$/)])
  })

  it('counts its additions in the row, and none is no count', () => {
    show(review(finding({ notes: [{ id: 'n1', by: 'rev', at, text: 'x' }] }), finding({ id: 'f2' })))
    expect(row().querySelector('[data-added] .sr-only')!.textContent).toBe('1 addition')
    expect(row('f2').querySelector('[data-added]')).toBeNull()
  })

  it('what is suggested stands in the row of an open one only', () => {
    const recommendation = { decision: 'defer', reason: 'rare' } as const
    show(review(finding({ recommendation }), finding({ id: 'f2', state: 'rejected', recommendation })))
    expect(became().textContent).toContain('Suggests defer ·')
    expect(became('f2').textContent).not.toContain('Suggests')
    click(button('Details of P2-1'))
    expect(row('f2').textContent).not.toContain('rare')
  })

  it('its number in an outside tracker is a chip, a link when it has one', () => {
    show(review(finding({ external: { system: 'jira', key: 'ABC-12', url: 'https://jira.example/ABC-12' } }), finding({ id: 'f2', external: { system: 'gh', key: '7' } })))
    const chip = (id: string) => became(id).querySelector('.ext-chip')!
    expect([chip('f1').textContent, chip('f1').getAttribute('href'), chip('f2').textContent, chip('f2').tagName]).toEqual(['jira:ABC-12', 'https://jira.example/ABC-12', 'gh:7', 'SPAN'])
  })
})

it('groups them by level, each with its count, in the order they were numbered', () => {
  show(review(finding({ id: 'a' }), finding({ id: 'b', name: 'P1-1', severity: 'P1' }), finding({ id: 'c', name: 'P2-2' })))
  expect([...host.querySelectorAll('h4')].map(h => h.textContent)).toEqual(['P11', 'P22'])
  expect([...host.querySelectorAll('[data-finding]')].map(r => r.getAttribute('data-finding'))).toEqual(['b', 'a', 'c'])
})

describe('what became of it', () => {
  it.each([
    ['open', 'L14The teamlead decides', false, false],
    ['accepted', 'Accepted by the teamlead', false, false],
    ['rejected', 'Rejected by the teamlead', true, true],
    ['deferred', 'Deferred by the teamlead', true, false],
    ['revised', 'Revise', false, false],
    ['scheduled', 'Scheduled', true, false],
    ['done', 'Done', true, false],
    ['dropped', 'Dropped', true, false],
  ] as const)('%s', (state, said, quiet, struck) => {
    show(review(finding({ state })))
    expect(became().textContent).toBe(said)
    const text = row().querySelector('[data-problem]')!
    expect(text.classList.contains('text-ink-2')).toBe(quiet)
    expect(text.classList.contains('line-through')).toBe(struck)
  })

  it('put off and picked since: the clock and the word, with nobody\'s mark, and no form; its deferral stays in the details', () => {
    show(review(finding({ state: 'scheduled', decidedBy: 'agent', decider: 'lead', decidedAt: '2026-12-26T10:00:00Z', note: 'later' })), { picked: 'f1' })
    expect([became().querySelectorAll('svg').length, became().querySelector('.lucide-clock')]).toEqual([1, expect.anything()])
    expect(row().textContent).toContain('Decided by lead')
    expect(row().textContent).toContain('Note: later')
    expect(row().querySelector('[data-decide]')).toBeNull()
  })

  it('dropped: by whom, and why, in the place of a note', () => {
    show(review(finding({ state: 'dropped', decidedBy: 'user', decidedBefore: 'deferred', decidedAt: '2026-12-26T10:00:00Z', note: 'obsolete' })), { picked: 'f1' })
    expect(row().textContent).toContain('Decided by you')
    expect(row().textContent).toContain('Dropped: obsolete')
    expect(row().textContent).not.toContain('Before you changed it')
  })

  it('open, with no teamlead there: the same words, an icon for the mark', () => {
    show(review(finding()), { lead: null })
    expect(became().textContent).toBe('The teamlead decides')
    expect(became().querySelector('svg')).not.toBeNull()
  })

  it('accepted, says every task it led to, each with its state, and goes there', () => {
    show(review(finding({ state: 'accepted', leadsTo: ['3', '4'] })), { others: [task('3', { state: 'running' }), task('4', { state: 'dropped' })] })
    expect(became().textContent).toBe('Accepted by the teamlead· Leads toi14#3 In progressi14#4 No longer needed')
    click(button('i14#4 No longer needed'))
    expect(onPick).toHaveBeenCalledWith('4')
  })

  it('accepted, keeps a task the list does not hold: its id, which leads there while the list is not read', () => {
    const id = '0193a000-0000-7000-8000-000000000003'
    const n = review(finding({ state: 'accepted', leadsTo: [id, '4'] }))
    show(n, { read: false })
    expect(became().textContent).toBe('Accepted by the teamlead· Leads to0193a0004')
    click(button('0193a000'))
    expect(onPick).toHaveBeenCalledWith(id)
    show(n, { others: [task('4')] })
    expect(became().textContent).toBe('Accepted by the teamlead· Leads to0193a000 not herei14#4 Done')
  })
})

describe('the one the address names', () => {
  it('is unfolded and brought into view; another is not', () => {
    const n = review(finding({ state: 'accepted', note: 'yes' }), finding({ id: 'f2', name: 'P2-2', state: 'rejected', note: 'no' }))
    show(n)
    expect(scrolled).not.toHaveBeenCalled()
    show(n, { picked: 'f2' })
    expect(scrolled).toHaveBeenCalledOnce()
    expect(row('f2').hasAttribute('data-picked')).toBe(true)
    expect(row('f2').classList.contains('picked'), 'the ink mark').toBe(true)
    expect(host.textContent).toContain('Note: no')
    expect(host.textContent).not.toContain('Note: yes')
  })

  it('gone to again, is unfolded again and brought into view; another is not', () => {
    const n = review(finding({ note: 'yes' }), finding({ id: 'f2', name: 'P2-2', note: 'no' }))
    show(n, { picked: 'f2' })
    click(button('Details of P2-2'))
    expect(host.textContent).not.toContain('Note: no')
    scrolled.mockClear()
    act(() => goToTask('p', { id: '2', intent: 'i1', finding: 'f2' }))
    expect(host.textContent).toContain('Note: no')
    expect(host.textContent).not.toContain('Note: yes')
    expect(scrolled).toHaveBeenCalledOnce()
    act(() => goToTask('p', { id: '2', intent: 'i1', finding: 'f2' }))
    expect(scrolled, 'unfolded already, and scrolled away from').toHaveBeenCalledTimes(2)
  })

  it('is set and unset by a click on its name or its text, and not by one on a chip in the text', () => {
    const id = '0193a000-0000-7000-8000-000000000002'
    const names: Names = { [id]: { kind: 'task', name: 'i14#2', title: 'task 2', project: 'p', intent: 'i1', earlier: false } }
    const n = review(finding({ problem: `As in ${id}, twice` }))
    show(n, { names })
    expect(row().querySelector('[data-problem]')!.textContent).toBe('As in i14#2 task 2, twice')
    click(button('P2-1'))
    click(row().querySelector('[data-problem]')!)
    expect(onPick.mock.calls).toEqual([['2', 'f1'], ['2', 'f1']])
    click(row().querySelector('[data-chip="task"]')!)
    expect(onPick).toHaveBeenCalledTimes(2)
    show(n, { names, picked: 'f1' })
    click(button('P2-1'))
    expect(onPick).toHaveBeenLastCalledWith('2', undefined)
  })
})

it('without names (a blind reader) an id is as it was written', () => {
  const id = '0193a000-0000-7000-8000-000000000002'
  show(review(finding({ problem: `As in ${id}` })))
  expect(row().textContent).toContain(`As in ${id}`)
  expect(row().querySelector('[data-chip]')).toBeNull()
})

// The present page's cases of a decision (work/TaskDetail.test.tsx, app/App.test.tsx), and whose it is.
describe('the user decides', () => {
  const NOTE = 'Note for the agent (optional)'
  const note = (id = 'f1') => row(id).querySelector<HTMLInputElement>(`input[aria-label="${NOTE}"]`)
  const enter = (field: HTMLInputElement, text: string) => {
    const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!
    act(() => { set.call(field, text); field.dispatchEvent(new Event('input', { bubbles: true })) })
  }
  const later = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms) })
  const open = (id = 'P2-1') => click(button(`Details of ${id}`))
  beforeEach(() => { vi.useFakeTimers(); sent.calls = []; sent.fails = undefined })
  afterEach(() => { vi.useRealTimers(); vi.restoreAllMocks() })

  it('an open one: a button for each decision, the suggested one marked, revise off until there is a note', () => {
    show(review(finding({ recommendation: { decision: 'reject', reason: 'rare' } })))
    open()
    const group = host.querySelector('[role="group"][aria-label="Decide on P2-1"]')!
    expect([...group.querySelectorAll('button')].map(b => b.textContent)).toEqual(['Accept', 'Revise', 'Reject(the agent suggests this)', 'Defer'])
    expect(button('Revise').disabled).toBe(true)
    expect(document.getElementById(button('Revise').getAttribute('aria-describedby')!)!.textContent).toBe('Revise needs a note saying how it is to be fixed.')
    enter(note()!, 'Use a set')
    expect(button('Revise').disabled).toBe(false)
    expect(host.textContent).not.toContain('Revise needs a note')
  })

  it('can be put off, with no reason, and by the user it says so', async () => {
    show(review(finding()))
    open()
    click(button('Defer'))
    await later(HOLD_MS)
    expect(sent.calls).toEqual([['f1', { decision: 'deferred', note: null }]])
    show(review(finding({ state: 'deferred', decidedBy: 'user', decidedAt: 'x' })))
    expect(became().textContent).toBe('Deferred by you')
  })

  it('is held three seconds and can be taken back, then sent once with its note', async () => {
    show(review(finding()))
    open()
    enter(note()!, ' Use a set ')
    click(button('Revise'))
    expect(note()).toBeNull()
    expect(row().querySelector('[data-decision]')!.textContent).toBe('Revise ·Not sent yetUndo')
    await later(HOLD_MS - 1)
    click(button('Undo'))
    await later(HOLD_MS)
    expect(sent.calls).toEqual([])
    expect(note()!.value).toBe(' Use a set ')
    click(button('Revise'))
    await later(HOLD_MS)
    expect(sent.calls).toEqual([['f1', { decision: 'revised', note: 'Use a set' }]])
    // Until the read has it, nothing else is offered; then the row says whose it is.
    expect(note()).toBeNull()
    show(review(finding({ state: 'revised', decidedBy: 'user', decidedAt: '2026-12-20T10:00:00Z', note: 'Use a set' })))
    expect(row().querySelector('[data-decision]')).toBeNull()
    expect(note()).toBeNull()
  })

  it.each([
    [new Refused(400, { code: 'x', message: 'It is already accepted', params: {} } as never), false],
    [new Unreachable(), true],
  ])('not recorded, or not known: said, and the form is back with its note', async (error, unknown) => {
    vi.spyOn(console, 'warn').mockImplementation(() => {})
    sent.fails = error
    show(review(finding()))
    open()
    enter(note()!, 'why')
    click(button('Reject'))
    await later(HOLD_MS)
    expect(row().querySelector('[data-decision="failed"]')!.textContent!.includes('may be recorded')).toBe(unknown)
    expect(note()!.value).toBe('why')
  })

  it("the teamlead's can be changed, the user's own shows what it was before", () => {
    show(review(finding({ state: 'accepted', decidedBy: 'agent', decidedAt: 'x' }), finding({ id: 'f2', name: 'P2-2', state: 'rejected', decidedBy: 'user', decidedAt: 'y', decidedBefore: 'accepted' })))
    open(); open('P2-2')
    expect(row().textContent).toContain('Decided by the teamlead. You can decide differently:')
    expect(note()).not.toBeNull()
    expect(became().textContent).toBe('Accepted by the teamlead')
    expect(became('f2').textContent).toBe('Rejected by you')
    expect(row('f2').textContent).toContain('Before you changed it: accepted')
    expect(note('f2')).toBeNull()
  })

  it.each([
    ['said', 'Waiting for you', true],
    ['noLead', 'No teamlead running: yours to decide', true],
    [undefined, 'The teamlead decides', false],
  ] as const)('whose an open one is: %s', (yours, text, you) => {
    show(review(finding()), { yours })
    expect(became().textContent).toContain(text)
    expect(became().querySelector('.text-you-ink') !== null).toBe(you)
  })

  it.each(['\u200b', ' \u2060 ', '\u202e'])('a note of nothing to be seen is none: revise stays off (%j)', invisible => {
    show(review(finding()))
    open()
    enter(note()!, invisible)
    expect(button('Revise').disabled).toBe(true)
    enter(note()!, `${invisible}Use a set`)
    expect(button('Revise').disabled).toBe(false)
    enter(note()!, invisible)
    expect(button('Revise').disabled).toBe(true)
  })

  const at = '2026-12-20T10:00:00Z'
  const added = [{ id: 'n1', by: 'rev', at, text: 'An expired one too' }]
  const theirs = { state: 'accepted', decidedBy: 'agent', decider: 'lead-9', decidedAt: at, note: 'real' } as const
  const details = () => row().querySelector('[data-came-place]')!.parentElement!.textContent
  const said = () => row().querySelector('[data-came]')?.textContent

  it.each([false, true])('what comes while it is unfolded waits behind a line; the buttons keep their place (on its way: %s)', async pending => {
    const suggestion = { recommendation: { decision: 'reject', reason: 'rare' } } as const
    show(review(finding(suggestion)))
    open()
    if (pending) click(button('Reject(the agent suggests this)'))
    const before = details()
    expect(said()).toBeUndefined()
    show(review(finding({ ...suggestion, notes: added })))
    expect(said()).toBe('1 new addition')
    show(review(finding({ ...suggestion, notes: added, ...theirs })))
    expect(said()).toBe('1 new addition · The decision changed')
    // The row says it at once, on a line of its own height.
    expect(became().textContent).toBe('Accepted by the teamlead')
    expect(details()!.replace(said()!, '')).toBe(before)
    expect(row().querySelector('[data-added]')).toBeNull()
    click(row().querySelector('[data-came]')!)
    expect(said()).toBeUndefined()
    for (const text of ['An expired one too', 'Decided by lead-9 · ', 'Note: real']) expect(row().textContent).toContain(text)
    expect(row().querySelector('[data-decision]') !== null).toBe(pending)
  })

  it("folded and unfolded again it is as it is now; the user's own decision is drawn at once, over one that came", async () => {
    show(review(finding()))
    open()
    show(review(finding({ notes: added })))
    open(); open()
    expect(said()).toBeUndefined()
    expect(row().textContent).toContain('An expired one too')
    show(review(finding({ notes: added, ...theirs })))
    click(button('Reject'))
    await later(HOLD_MS)
    // Recorded and not read yet: nothing is offered again.
    expect(row().querySelector('[data-decision="recorded"]')).not.toBeNull()
    show(review(finding({ notes: added, state: 'rejected', decidedBy: 'user', decidedAt: '2026-12-20T11:00:00Z', decidedBefore: 'accepted' })))
    expect(row().querySelector('[data-decide], [data-decision], [data-came]')).toBeNull()
    expect(row().textContent).toContain('Decided by you · ')
    expect(row().textContent).toContain('Before you changed it: accepted')
  })

  // The first answer was lost, the decision was recorded and read while the form was held: sent
  // again it is the one there, so its time is the same as when the form was used.
  it('a decision sent again after a lost answer settles, though the read has the same time as before', async () => {
    vi.spyOn(console, 'warn').mockImplementation(() => {})
    sent.fails = new Unreachable()
    show(review(finding()))
    open()
    enter(note()!, ' Use a set ')
    click(button('Revise'))
    await later(HOLD_MS)
    show(review(finding({ state: 'revised', decidedBy: 'user', decidedAt: at, note: 'Use a set' })))
    expect(row().querySelector('[data-decision="failed"]')).not.toBeNull()
    sent.fails = undefined
    click(button('Revise'))
    await later(HOLD_MS)
    expect(sent.calls).toEqual([1, 2].map(() => ['f1', { decision: 'revised', note: 'Use a set' }]))
    expect(row().querySelector('[data-decide], [data-decision], [data-came]')).toBeNull()
    expect(row().textContent).toContain('Decided by you · ')
    expect(row().textContent).toContain('Note: Use a set')
  })

  it.each([
    ['another decision', { state: 'rejected', note: 'Use a set' }],
    ['another note', { state: 'revised', note: 'Use a list' }],
  ] as const)('recorded, and the read still has %s of the same time: it goes on waiting for its own', async (_, there) => {
    show(review(finding()))
    open()
    show(review(finding({ ...there, decidedBy: 'user', decidedAt: at })))
    enter(note()!, 'Use a set')
    click(button('Revise'))
    await later(HOLD_MS)
    expect(row().querySelector('[data-decision="recorded"]')).not.toBeNull()
    show(review(finding({ state: 'revised', decidedBy: 'user', decidedAt: '2026-12-20T11:00:00Z', note: 'Use a set' })))
    expect(row().querySelector('[data-decision]')).toBeNull()
  })

  it('says who decided, by the name recorded, for a pointer, the keyboard and a screen reader, and when', () => {
    show(review(finding(theirs)), { lead: 'lead-14' })
    const who = became().querySelector<HTMLElement>('[data-decider]')!
    expect([who.getAttribute('aria-label'), who.tabIndex]).toEqual(['lead-9', 0])
    expect(row().textContent).not.toContain('Decided by')
    open()
    expect(row().querySelector('[data-decided]')!.textContent).toMatch(/^Decided by lead-9 · .*2026/)
    show(review(finding({ state: 'rejected', decidedBy: 'user', decidedAt: at })))
    expect(became().querySelector('[data-decider]')).toBeNull()
  })

  it('keeps the note with its finding while it is folded, and gives it to no other', () => {
    show(review(finding(), finding({ id: 'f2', name: 'P2-2' })))
    open(); open('P2-2')
    enter(note()!, 'Check the token expiry too')
    open()
    expect(note()).toBeNull()
    open()
    expect([note()!.value, note('f2')!.value]).toEqual(['Check the token expiry too', ''])
  })
})

describe('a list corrected while the panel is open', () => {
  const later = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms) })
  beforeEach(() => { vi.useFakeTimers(); sent.calls.splice(0); sent.added.splice(0); sent.fails = undefined })
  afterEach(() => vi.useRealTimers())
  const type = (e: Element, text: string) => act(() => {
    Object.getOwnPropertyDescriptor(Object.getPrototypeOf(e), 'value')!.set!.call(e, text)
    e.dispatchEvent(new Event('input', { bubbles: true }))
  })
  const drawn = () => [...host.querySelectorAll('[data-finding]')].map(r => r.getAttribute('data-finding'))
  const came = () => host.querySelector<HTMLElement>('[data-came="findings"]')
  const next = (...f: Finding[]) => show({ ...review(...f), amended: '2026-12-20T11:00:00Z' })
  const lists: [string, Finding[]][] = [['another list', [finding({ id: 'g1' })]], ['an empty one', []]]
  const text = () => row().querySelector<HTMLInputElement>('[data-decide] input')!

  it.each(lists)('to %s: what is written stays, read-only, until it is discarded; nothing takes its place', async (_, list) => {
    show(review(finding({ recommendation: { decision: 'defer', reason: 'One line fixes it' } })))
    click(button('Details of P2-1'))
    type(text(), 'Use a set')
    click(button('Add to this finding…'))
    const added = row().querySelector('textarea')!
    type(added, 'And revoked ones')
    next(...list)
    expect(drawn()).toEqual(['f1'])
    expect(became().textContent).toBe('Suggests defer ·Replaced by a corrected list')
    // Every line over the form is still there.
    expect(row().textContent).toContain('Suggests defer: One line fixes it')
    expect([text().value, text().readOnly, added.value, added.readOnly]).toEqual(['Use a set', true, 'And revoked ones', true])
    expect([...row().querySelectorAll('[data-late="replaced"]')].map(e => e.textContent)).toEqual(Array(2).fill('The finding was replaced: this cannot be sent'))
    expect([button('Accept').disabled, button('Revise').disabled, button('Add').disabled]).toEqual([true, true, true])
    expect(host.textContent).not.toContain('none left')
    expect(came()?.textContent).toBe(list.length ? 'The findings were replaced' : undefined)
    // Folded, the new list is there, and the text still is.
    click(button('Details of P2-1'))
    expect([drawn(), came()]).toEqual([['f1', ...list.map(f => f.id)], null])
    click(button('Details of P2-1'))
    expect(text().value).toBe('Use a set')
    const discard = () => [...row().querySelectorAll('button')].filter(b => b.textContent === 'Discard')
    click(discard()[0])
    expect(row().querySelector('textarea')!.value).toBe('And revoked ones')
    click(discard()[0])
    click(button('Details of P2-1'))
    expect(drawn()).toEqual(list.map(f => f.id))
    expect(host.textContent!.includes('none left')).toBe(list.length === 0)
  })

  it('a panel opened after it has the text too; a finding with nothing of the user goes', () => {
    show(review(finding(), finding({ id: 'f2', name: 'P2-2' })))
    click(button('Details of P2-1'))
    type(text(), 'Use a set')
    show(task('3'))
    next(finding({ id: 'g1' }))
    expect(drawn()).toEqual(['f1', 'g1'])
  })

  it.each([
    ['a decision on its way, refused', 'refused'],
    ['an addition on its way, recorded', 'recorded'],
    ['an addition on its way, refused', 'lost'],
  ])('%s: what came of it is said', async (_, how) => {
    vi.spyOn(console, 'warn').mockImplementation(() => {})
    let end!: () => void
    const wait = new Promise<void>((ok, no) => { end = () => how === 'recorded' ? ok() : no(new Refused(404, { code: 'x', message: 'It is not here', params: {} } as never)) })
    sent.waits = wait
    show(review(finding()))
    click(button('Details of P2-1'))
    if (how === 'refused') { click(button('Accept')); await later(HOLD_MS) } else {
      click(button('Add to this finding…'))
      type(row().querySelector('textarea')!, 'And revoked ones')
      await act(async () => button('Add').click())
    }
    next(finding({ id: 'g1' }))
    click(button('Details of P2-1'))
    expect(drawn()).toEqual(['f1', 'g1'])
    await act(async () => end())
    click(button('Details of P2-1'))
    expect(row().textContent).toContain(how === 'recorded' ? 'Your addition was recorded before the finding was replaced' : 'It is not here')
    if (how === 'lost') expect(row().querySelector('textarea')!.value).toBe('And revoked ones')
    click([...row().querySelectorAll('button')].filter(b => b.textContent === 'Discard').pop()!)
    click(button('Details of P2-1'))
    expect(drawn()).toEqual(['g1'])
    sent.waits = undefined
  })

  it('what is added comes above no unfolded finding, unless it is led to; with none unfolded, at once', () => {
    const p2 = finding(), p1 = finding({ id: 'g1', name: 'P1-1', severity: 'P1' }), p3 = finding({ id: 'g3', name: 'P3-1', severity: 'P3' })
    show(review(p2))
    click(button('Details of P2-1'))
    show(review(p1, p2))
    expect([drawn(), came()!.textContent]).toEqual([['f1'], '1 new finding'])
    show(review(p1, p2, p3))
    expect([drawn(), came()!.textContent]).toEqual([['f1'], '2 new findings'])
    click(came()!)
    expect([drawn(), came()]).toEqual([['g1', 'f1', 'g3'], null])
    const p4 = finding({ id: 'g4', name: 'P1-2', severity: 'P1' })
    show(review(p1, p4, p2, p3), { picked: 'g4' })
    expect([drawn(), came()]).toEqual([['g1', 'g4', 'f1', 'g3'], null])
    show(review(p1, p4, p2, p3))
    click(button('Details of P2-1'))
    show(review(p1, p2, p3))
    expect([drawn(), came()]).toEqual([['g1', 'f1', 'g3'], null])
  })

  // A correction writes the note into a message of its own: another message is not another text.
  it.each([
    ['a long note in another message, the same as far as known', { whole: 'm2' }, 'The delivery was updated'],
    ['another beginning', { note: 'ran two', whole: 'm2' }, 'The delivery note changed'],
    ['short now', { whole: undefined }, 'The delivery note changed'],
    ['another file', { whole: 'm2', files: [{ id: 'x', name: 'b.log', mime: 'text/plain', size: 2 }] }, 'The delivery note changed'],
    ['nothing', {}, undefined],
  ])('a tests task under an unfolded finding: %s', (_, change, says) => {
    const tests = (o: object) => { const t = review(finding()); return { ...t, its: { kind: 'tests' } as Task['its'], output: { ...t.output, note: 'ran', whole: 'm1', files: [], ...o } } }
    show(tests({}))
    click(button('Details of P2-1'))
    show(tests(change))
    expect(came()?.textContent).toBe(says)
  })

  it('a tests task\'s note and files, above its findings, wait too', () => {
    const tests = (note: string, files: string[]) => { const t = review(finding()); return { ...t, its: { kind: 'tests' } as Task['its'], output: { ...t.output, note, files: files.map(name => ({ id: name, name, mime: 'text/plain', size: 1 })) } } }
    const above = () => host.querySelector('[data-above]')!.textContent
    show(tests('ran', []))
    show(tests('ran two', []))
    expect(above()).toBe('ran two')
    click(button('Details of P2-1'))
    for (const [note, files] of [['ran three', []], ['ran two', ['a.log']]] as const) {
      show(tests(note, [...files]))
      expect([above(), came()!.textContent]).toEqual(['ran two', 'The delivery note changed'])
    }
    click(came()!)
    expect([above(), came()]).toEqual(['ran twoa.log', null])
    // The same file, as the next message's own copy.
    const copied = tests('ran two', ['a.log'])
    copied.output.files![0]!.id = 'copy'
    show(copied)
    expect(came()).toBeNull()
  })

  const add = async (words: string, press = true) => {
    if (!row().querySelector('textarea')) click(button('Add to this finding…'))
    type(row().querySelector('textarea')!, words)
    if (press) await act(async () => button('Add').click())
  }
  const discards = () => [...row().querySelectorAll('button')].filter(b => b.textContent === 'Discard')
  const n9 = { id: 'n9', by: 'user', you: true, at: '2026-12-20T10:00:00Z', text: 'one' }

  // The first addition recorded, shown by a read or not yet; a second being written.
  it.each([
    ['shown', ...lists[0]], ['shown', ...lists[1]], ['not shown', ...lists[0]], ['not shown', ...lists[1]],
  ])('the first addition %s, a second written, then %s: the second is there, and is what Discard discards', async (first, _, list) => {
    show(review(finding()))
    click(button('Details of P2-1'))
    await add('one')
    if (first === 'shown') show(review(finding({ notes: [n9] })))
    await add('two', false)
    next(...list)
    show(task('3'))
    next(...list)
    click(button('Details of P2-1'))
    expect(row().querySelector('textarea')!.value).toBe('two')
    expect(row().querySelector('[data-added-before]')).toBeNull()
    click(discards()[0])
    expect(row().querySelector('textarea')).toBeNull()
    if (first === 'not shown') {
      expect(row().querySelector('[data-added-before]')).not.toBeNull()
      click(discards()[0])
    }
    click(button('Details of P2-1'))
    expect(drawn()).toEqual(list.map(f => f.id))
  })

  it.each([false, true])('an addition taken with the panel closed, its list replaced: said when it is opened (not read back: %s)', async unread => {
    let end!: () => void
    sent.waits = new Promise<void>(ok => { end = ok })
    sent.unread = unread
    show(review(finding()))
    click(button('Details of P2-1'))
    await add('one')
    show(task('3'))
    await act(async () => end())
    sent.waits = undefined
    sent.unread = false
    next(finding({ id: 'g1' }))
    expect(drawn()).toEqual(['f1', 'g1'])
    click(button('Details of P2-1'))
    expect(row().querySelector('[data-added-before]')!.textContent).toContain('Your addition was recorded')
    // Read after all, it is told: nothing is kept of it.
    show(review(finding({ notes: [n9] })))
    expect(decisions.adding).toEqual({})
  })

  it("an ordinary review's note and files, under its findings, come at once and let nothing above in", () => {
    const at = (note: string, copy: string, ...f: Finding[]) => { const t = review(...f); return { ...t, output: { ...t.output, note, files: [{ id: copy, name: 'a.log', mime: 'text/plain', size: 1 }] } } }
    const p1 = finding({ id: 'g1', name: 'P1-1', severity: 'P1' })
    show(at('read', 'c1', finding()))
    click(button('Details of P2-1'))
    for (const [note, copy] of [['read', 'c2'], ['read again', 'c3']] as const) {
      show(at(note, copy, p1, finding()))
      expect([host.querySelector('[data-above]')!.textContent, drawn(), came()!.textContent]).toEqual([`${note}a.log`, ['f1'], '1 new finding'])
    }
    click(button('Details of P2-1'))
    expect(drawn()).toEqual(['g1', 'f1'])
  })

  it('keeps nothing of a finding nobody draws, but where the user has something, and that until it is over', async () => {
    const kept = () => [...decisions.drawn.values()].flatMap(of => [...of.keys()])
    const away = () => show(task('3'))
    show(review(finding(), finding({ id: 'f2', name: 'P2-2' })))
    expect(kept()).toEqual(['f1', 'f2'])
    away()
    expect(decisions.drawn.size).toBe(0)
    show(review(finding(), finding({ id: 'f2', name: 'P2-2' })))
    click(button('Details of P2-1'))
    type(text(), 'Use a set')
    away()
    expect(kept()).toEqual(['f1'])
    next()
    click(button('Details of P2-1'))
    click(discards()[0])
    away()
    expect(decisions.drawn.size).toBe(0)
    // A decision sent with the panel closed.
    show(review(finding()))
    click(button('Details of P2-1'))
    click(button('Accept'))
    away()
    expect(kept()).toEqual(['f1'])
    await later(HOLD_MS)
    expect([sent.calls.length, decisions.drawn.size]).toEqual([1, 0])
  })
})
