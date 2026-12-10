import { describe, expect, it } from 'vitest'
import type { Agent, Intent, Team } from '../api/types'
import { actsOf, agentFact, agentLine, managerStartable, rankFor, stateAct } from './words'

const agent = (state: Agent['state'], more: Partial<Agent> = {}): Agent => ({
  id: 'a', machine: 'm', project: 'p', intent: null, role: 'manager', name: 'mgr', harness: 'codex', model: null, generation: 2, turn: null,
  state, state_since_ms: 1000, unusable_reason: null, unusable_since_ms: null, started_by: { kind: 'user' }, start_error: null,
  runs_model: null, runs_version: null, closed_generation: null, blind: null, situation: { row: 15 }, ...more,
})
const intent = (state: Intent['state'], more: Partial<Intent> = {}): Intent => ({
  id: 'i', project: 'p', no: 3, title: 't', goal: 'g', state, rank: 3, size: null, machine: null, brief: null, lead: { harness: 'codex', model: null },
  supersedes: null, split_from: null, close_note: null, ...more,
})
const team = (state: Team['state']): Team => ({ id: 't', intent: 'i', machine: 'm', state, lead: 'a', tried: 1, fail_reason: null, handoff: null })

describe('a line from its row (page.md 5.3)', () => {
  it('says each state the row gives, in its colour; violet only where the user acts', () => {
    expect(agentLine(agent('working', { turn: 7 }))).toEqual({ key: 'agent.workingTurn', values: { turn: 7 }, tone: 'amber' })
    expect(agentLine(agent('blocked')).tone).toBe('you')
    expect(agentLine(agent('lost')).tone).toBe('hold')
    expect(agentLine(agent('stopped', { start_error: 'no binary' }))).toEqual({ key: 'agent.stoppedWhy', values: { why: 'no binary' }, tone: 'neutral' })
    expect(agentLine(agent('idle')).tone).toBe('neutral')
    expect(agentLine(null).key).toBe('agent.none')
    // A harness that cannot be used is a fact beside the state, not a state (rows 12, 12a).
    expect(agentLine(agent('idle', { unusable_reason: 'quota', unusable_since_ms: 500 })).key).toBe('agent.idle')
    expect(agentFact(agent('idle', { unusable_reason: 'quota', unusable_since_ms: 500 }))).toEqual({ key: 'agent.quota', values: { since: 500 }, tone: 'neutral' })
    expect(agentFact(agent('working', { unusable_reason: 'sign_in', unusable_since_ms: 500 }))).toEqual({ key: 'agent.signIn', values: { since: 500 }, tone: 'you' })
    expect(agentFact(agent('idle'))).toBeNull()
    // A role's row never started: closed at start 0, and no state word, only the 0.
    expect(agentLine(agent('closed', { generation: 0, harness: null, machine: null, started_by: null }))).toEqual({ key: 'agent.starts', values: { n: 0 }, tone: 'neutral' })
    expect(agentLine(agent('closed')).key).toBe('agent.closed')
  })

  it('a manager is started again when closed or stopped, or when there is none (W6)', () => {
    expect(managerStartable(null)).toBe(true)
    expect(managerStartable(agent('closed'))).toBe(true)
    expect(managerStartable(agent('stopped'))).toBe(true)
    expect(managerStartable(agent('idle'))).toBe(false)
    expect(managerStartable(agent('lost'))).toBe(false)
  })
})

describe("an intent's actions, each in the state its row allows (page.md 10)", () => {
  it('a draft: edit, lead, delegate, abandon, supersede; delegate on its state line', () => {
    expect(actsOf(intent('draft'), undefined, null)).toEqual(['edit', 'lead', 'delegate', 'abandon', 'supersede'])
    expect(stateAct(intent('draft'), undefined, null)).toBe('delegate')
  })
  it('delegated: start again only when its start failed or its teamlead is down; done only when finished', () => {
    expect(actsOf(intent('delegated'), team('working'), agent('working', { role: 'teamlead' }))).toEqual(['edit', 'abandon', 'supersede', 'split'])
    expect(actsOf(intent('delegated'), team('failed'), null)).toContain('startAgain')
    expect(actsOf(intent('delegated'), team('working'), agent('stopped', { role: 'teamlead' }))).toContain('startAgain')
    expect(actsOf(intent('delegated'), team('finished'), agent('closed', { role: 'teamlead' }))).toEqual(['edit', 'abandon', 'supersede', 'split', 'done'])
    expect(stateAct(intent('delegated'), team('finished'), null)).toBe('done')
    expect(actsOf(intent('done'), team('finished'), null)).toEqual([])
  })
})

describe('ranking in one write (W11)', () => {
  // W11's contract (permissions.md W11; work::rank_intent): one write sets one intent's rank, a
  // whole number; the list is in the order (rank, no, id). A drop that no whole number can
  // express for that intent is not sent: the page never reports a place it did not get.
  type R = { id: string; no: number; rank: number }
  const at = (no: number, rank: number): R => ({ id: `i${no}`, no, rank })
  const order = (xs: R[]) => [...xs].sort((a, b) => a.rank - b.rank || a.no - b.no || (a.id < b.id ? -1 : 1))
  /** The list after `x` takes rank `r`. */
  const after = (list: R[], x: R, r: number) => order(list.map(i => (i === x ? { ...i, rank: r } : i)))
  /** Whether some whole rank puts `x` just before `before` (none: at the end). */
  const possible = (list: R[], x: R, before: R | undefined) => {
    const rs = list.map(i => i.rank)
    for (let r = Math.min(...rs) - 2; r <= Math.max(...rs) + 2; r++) {
      const ids = after(list, x, r).map(i => i.id)
      const want = list.filter(i => i !== x).map(i => i.id)
      want.splice(before ? want.indexOf(before.id) : want.length, 0, x.id)
      if (ids.join() === want.join()) return true
    }
    return false
  }
  /** A drop of `x` just before `before`, as the page makes it. */
  const drop = (list: R[], x: R, before: R | undefined) => {
    const rest = list.filter(i => i !== x)
    const k = before ? rest.indexOf(before) : rest.length
    return rankFor(x, rest[k - 1], rest[k])
  }

  it('puts the intent where it was dropped, with ranks as dense as no', () => {
    const list = [at(1, 1), at(2, 2), at(3, 3), at(4, 4)]
    for (const [x, before] of [[3, 0], [0, 3], [3, 1], [1, undefined]] as const) {
      const moved = list[x]!
      const b = before === undefined ? undefined : list[before]
      const r = drop(list, moved, b)
      expect(r).not.toBeNull()
      const want = list.filter(i => i !== moved).map(i => i.id)
      want.splice(b ? want.indexOf(b.id) : want.length, 0, moved.id)
      expect(after(list, moved, r!).map(i => i.id)).toEqual(want)
    }
  })

  it('two moves in a row: the second is sent only where a whole rank can put it', () => {
    // 3 before 2, then 4 before 3: 1 and 3 share rank 1, and 4 cannot come between them.
    let list = [at(1, 1), at(2, 2), at(3, 3), at(4, 4)]
    const x3 = list[2]!
    const r3 = drop(list, x3, list[1])
    expect(r3).not.toBeNull()
    list = after(list, x3, r3!)
    expect(list.map(i => i.no)).toEqual([1, 3, 2, 4])
    const x4 = list.find(i => i.no === 4)!
    expect(drop(list, x4, list.find(i => i.no === 3))).toBeNull()
  })

  it('every drop on random lists either lands exactly where it was dropped or is not sent, and only when no rank can', () => {
    let seed = 7
    const rnd = (n: number) => ((seed = (seed * 1103515245 + 12345) % 2 ** 31) % n)
    for (let round = 0; round < 400; round++) {
      const n = 2 + rnd(6)
      let list = order(Array.from({ length: n }, (_, k) => at(k + 1, rnd(4))))
      for (let move = 0; move < 6; move++) {
        const x = list[rnd(n)]!
        const rest = list.filter(i => i !== x)
        const k = rnd(rest.length + 1)
        const before = rest[k]
        const r = drop(list, x, before)
        if (r === null) {
          expect(possible(list, x, before)).toBe(false)
          continue
        }
        const want = rest.map(i => i.id)
        want.splice(k, 0, x.id)
        list = after(list, x, r)
        expect(list.map(i => i.id)).toEqual(want)
      }
    }
  })
})
