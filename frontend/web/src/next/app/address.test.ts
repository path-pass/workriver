import { describe, expect, it } from 'vitest'
import { format, parse, type Address } from './address'
import { intentView } from './Middle'

const P = '0193a000-0000-7000-8000-000000000001'
const I = '0193a000-0000-7000-8000-000000000002'
const NEW = '0193a000-0000-7000-8000-000000000003'

describe('addresses (page.md 3.3)', () => {
  it('an_address_names_ids_and_survives_a_supersede', () => {
    const at: Address = { kind: 'intent', project: P, intent: I, view: 'code', task: 't1', right: 'needs' }
    const text = format(at)
    // Ids only: no display number (`i14`) anywhere in it.
    expect(text).toBe(`/p/${P}/i/${I}?view=code&task=t1&right=needs`)
    expect(parse(...split(text))).toEqual(at)
    // The intent is superseded: a new intent with a new id. The old address still names the
    // old intent, which is then shown as the earlier attempt; the new one has its own.
    const superseded = parse(`/p/${P}/i/${I}`)
    expect(superseded).toEqual({ kind: 'intent', project: P, intent: I })
    expect(format({ kind: 'intent', project: P, intent: NEW })).not.toBe(format(superseded))
    // A display number is not an id of an address: `/p/P/i/i14` names an intent whose id is
    // "i14", which no intent has, so it shows "not here"; it never resolves a number.
    expect(parse(`/p/${P}/i/i14`)).toEqual({ kind: 'intent', project: P, intent: 'i14' })
  })

  it('every address of 3.3 reads back as written', () => {
    const all: Address[] = [
      { kind: 'home' },
      { kind: 'home', right: 'needs' },
      { kind: 'sign-in' },
      { kind: 'project', project: P },
      { kind: 'project', project: P, view: 'merges', thread: 'm1', message: 'm2' },
      { kind: 'project', project: P, view: 'schedules' },
      { kind: 'project', project: P, view: 'schedules', schedule: 's1', thread: 'm1', message: 'm2' },
      { kind: 'intent', project: P, intent: I, view: 'agents', agent: 'a1' },
      { kind: 'intent', project: P, intent: I, thread: 'm1', message: 'm3' },
      { kind: 'intent', project: P, intent: I, task: 't1', talk: 'channel' },
      { kind: 'intent', project: P, intent: I, task: 't1', thread: 'm1', talk: 'channel' },
      { kind: 'intent', project: P, intent: I, commit: '0123456789abcdef', thread: 'm1' },
      { kind: 'intent', project: P, intent: I, view: 'code', line: 'l1', commit: '0123456789abcdef' },
      { kind: 'intent', project: P, intent: I, view: 'code', line: 'l1' },
      { kind: 'intent', project: P, intent: I, view: 'code', task: 't1', finding: 'f1', line: 'l1', commit: '0123456789abcdef', thread: 'm1', talk: 'channel' },
      { kind: 'intent', project: P, intent: I, view: 'agents', task: 't1', agent: 'a1' },
      { kind: 'machines' },
      { kind: 'intent', project: P, intent: I, view: 'answer', task: 't1', message: 'm1' },
      { kind: 'intent', project: P, intent: I, view: 'answer', of: 'm1', thread: 'm2', message: 'm3', right: 'needs' },
      { kind: 'project', project: P, view: 'answer', of: 'm1', message: 'm1' },
      { kind: 'intent', project: P, intent: I, task: 't1', finding: 'f1', talk: 'channel' },
      { kind: 'intent', project: P, intent: I, task: 't1', thread: 'm1', talk: 'channel', right: 'needs' },
      { kind: 'machines', machine: 'mc1', right: 'needs' },
    ]
    for (const a of all) expect(parse(...split(format(a)))).toEqual(a)
  })

  it('"channel" stands beside a picked task only: without one the channel is what is shown anyway', () => {
    expect(parse(`/p/${P}/i/${I}`, '?talk=channel')).toEqual({ kind: 'intent', project: P, intent: I })
    expect(format({ kind: 'intent', project: P, intent: I, talk: 'channel' })).toBe(`/p/${P}/i/${I}`)
    expect(parse(`/p/${P}`, '?talk=channel')).toEqual({ kind: 'project', project: P })
  })

  it('a commit of no task is picked in place of a task, and shows the flow', () => {
    expect(parse(`/p/${P}/i/${I}`, '?task=t1&commit=0123')).toEqual({ kind: 'intent', project: P, intent: I, task: 't1' })
    expect(format({ kind: 'intent', project: P, intent: I, task: 't1', commit: '0123' })).toBe(`/p/${P}/i/${I}?task=t1`)
    localStorage.setItem('workriver.next.intent-view', 'code')
    expect(intentView({ kind: 'intent', project: P, intent: I, commit: '0123' })).toBe('flow')
  })

  it('the page of one thing names a gate or a message, and is no view without one; what the page is of is not the message the conversation is at', () => {
    expect(format({ kind: 'project', project: P, view: 'answer', of: 'm1', message: 'm2' })).toBe(`/p/${P}?view=answer&message=m1#m-m2`)
    expect(parse(`/p/${P}/i/${I}`, '?view=answer&task=t1&message=m1')).toEqual({ kind: 'intent', project: P, intent: I, view: 'answer', task: 't1' })
    expect(parse(`/p/${P}/i/${I}`, '?view=answer')).toEqual({ kind: 'intent', project: P, intent: I })
    expect(parse(`/p/${P}`, '?view=answer&task=t1')).toEqual({ kind: 'project', project: P })
    expect(parse(`/p/${P}/i/${I}`, '?view=code&message=m1')).toEqual({ kind: 'intent', project: P, intent: I, view: 'code' })
    expect(format({ kind: 'intent', project: P, intent: I, view: 'code', of: 'm1' })).toBe(`/p/${P}/i/${I}?view=code`)
  })

  it('a line is named in the code view only', () => {
    expect(parse(`/p/${P}/i/${I}`, '?line=l1&commit=0123')).toEqual({ kind: 'intent', project: P, intent: I, commit: '0123' })
    expect(format({ kind: 'intent', project: P, intent: I, view: 'flow', line: 'l1' })).toBe(`/p/${P}/i/${I}?view=flow`)
  })

  it('a finding is named in its review only', () => {
    expect(parse(`/p/${P}/i/${I}`, '?finding=f1')).toEqual({ kind: 'intent', project: P, intent: I })
    expect(format({ kind: 'intent', project: P, intent: I, finding: 'f1' })).toBe(`/p/${P}/i/${I}`)
  })

  it('an address with a task shows the flow, whatever view this browser kept; the kept one is not changed', () => {
    localStorage.setItem('workriver.next.intent-view', 'code')
    const at = { kind: 'intent', project: P, intent: I } as const
    expect(intentView(at)).toBe('code')
    expect(intentView({ ...at, task: 't1' })).toBe('flow')
    expect(intentView({ ...at, task: 't1', view: 'agents' })).toBe('agents')
    expect(intentView(at)).toBe('code')
    localStorage.clear()
  })

  it('what is not an address of the page is unknown, and a bad value is left out', () => {
    expect(parse('/p')).toEqual({ kind: 'unknown', path: '/p' })
    expect(parse('/x/y')).toEqual({ kind: 'unknown', path: '/x/y' })
    expect(parse(`/p/${P}/i`)).toEqual({ kind: 'unknown', path: `/p/${P}/i` })
    expect(parse(`/p/${P}`, '?view=flow')).toEqual({ kind: 'project', project: P })
    expect(parse(`/p/${P}/i/${I}`, '?view=todos&task=a%2Fb')).toEqual({ kind: 'intent', project: P, intent: I })
  })
})

function split(text: string): [string, string, string] {
  const u = new URL(text, 'http://127.0.0.1')
  return [u.pathname, u.search, u.hash]
}
