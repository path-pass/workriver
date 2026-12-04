import { describe, expect, it } from 'vitest'
import type { Agent, Intent, Team } from '../api/types'
import { actsOf, agentLine, managerStartable, rankBetween, stateAct } from './words'

const agent = (state: Agent['state'], more: Partial<Agent> = {}): Agent => ({
  id: 'a', machine: 'm', project: 'p', intent: null, role: 'manager', name: 'mgr', harness: 'codex', model: null, generation: 2, turn: null,
  state, state_since_ms: 1000, quota_until: null, started_by: { kind: 'user' }, start_error: null, ...more,
})
const intent = (state: Intent['state'], more: Partial<Intent> = {}): Intent => ({
  id: 'i', project: 'p', no: 3, title: 't', goal: 'g', state, rank: 3, machine: null, brief: null, lead: { harness: 'codex', model: null },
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
  const at = (no: number, rank: number) => ({ id: `i${no}`, no, rank })
  const order = (xs: { id: string; no: number; rank: number }[]) =>
    [...xs].sort((a, b) => a.rank - b.rank || a.no - b.no || (a.id < b.id ? -1 : 1)).map(x => x.id)
  it('puts the intent where it was dropped, with ranks as dense as no', () => {
    const list = [at(1, 1), at(2, 2), at(3, 3), at(4, 4)]
    for (const [x, above, below] of [[3, undefined, 0], [0, 2, 3], [3, 0, 1], [1, 3, undefined]] as const) {
      const moved = list[x]!
      const rest = list.filter(i => i !== moved)
      const a = above === undefined ? undefined : list[above]
      const b = below === undefined ? undefined : list[below]
      const r = rankBetween(moved, a, b)
      const result = order([...rest, { ...moved, rank: r }])
      const want = rest.map(i => i.id)
      want.splice(b ? want.indexOf(b.id) : want.length, 0, moved.id)
      expect(result).toEqual(want)
    }
  })
})
