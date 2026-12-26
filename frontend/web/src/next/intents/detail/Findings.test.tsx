// A review's findings, mounted: the reason of a decision, what became of each, where it led.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import '@/i18n'
import '@/i18n/next'
import type { Names } from '../../api/wire'
import { goToTask } from '../../app/route'
import { RefsContext } from '../../chat/refs'
import type { Finding, Task, Unit } from './types'
import { Findings } from './Findings'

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

const show = (n: Task, { others = [] as Task[], lead = 'lead-14' as string | null, picked = undefined as string | undefined, names = undefined as Names | undefined, read = true } = {}) => act(() => root.render(
  <TooltipProvider>
    <RefsContext.Provider value={{ project: 'p', names, agents: undefined }}>
      <Findings unit={{ id: 'u1', project: 'p', tasks: [n, ...others], read } satisfies Unit} n={n} finding={picked} lead={lead ?? undefined} onPick={onPick} />
    </RefsContext.Provider>
  </TooltipProvider>,
))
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
    ['revised', 'To be fixed as said', false, false],
  ] as const)('%s', (state, said, quiet, struck) => {
    show(review(finding({ state })))
    expect(became().textContent).toBe(said)
    const text = row().querySelector('[data-problem]')!
    expect(text.classList.contains('text-ink-2')).toBe(quiet)
    expect(text.classList.contains('line-through')).toBe(struck)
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
