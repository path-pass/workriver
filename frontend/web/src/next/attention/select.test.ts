// The rows of "needs you", their groups and their order: the present page's (its case here was a
// task's discussion, which the new model does not have).
import { describe, expect, it } from 'vitest'
import { GROUPS, inbox } from './select'
import type { AllNeeds } from './shared'

const at = (m: number) => new Date(m * 60_000).toISOString()
const n = {
  project_titles: {}, names: {},
  gates: [{ task: 'g2', since: at(9) }, { task: 'g1', since: at(1) }],
  approvals: [{ approval: { id: 'a2' }, since: at(8) }, { approval: { id: 'a1' }, since: at(7) }],
  questions: [{ message: 'q2', since: at(10) }, { message: 'q1', since: at(2) }],
  rules: [{ message: 'v1', since: at(6) }],
  stopped: [{ task: 's1', since_ms: 5 * 60_000 }],
  leads: [{ intent: 'i1', since_ms: 0 }],
  managers: [{ project: 'p2', since_ms: 60_000 }],
  findings: [
    { task: 'r3', since: at(1), open: [0, 0, 3] },
    { task: 'r2', since: at(6), open: [1, 0, 0] },
    { task: 'r1', since: at(5), open: [2, 1, 0] },
  ],
  sign_in: [{ machine: 'm', harness: 'claude', since_ms: 60_000 }],
  quota: [{ machine: 'm', harness: 'claude', since_ms: 90_000 }],
  cut_off: [{ machine: 'far', since_ms: 2 * 60_000 }],
  failing: { machine: 'm', since_ms: 3 * 60_000 },
  messages: [{ id: 'm1', created_at: at(4) }, { id: 'm2', created_at: at(3) }],
} as unknown as AllNeeds

describe('what needs the user', () => {
  it('stands in the present groups: who asks and waits, who stopped, what only the user can do (gates, questions, changes of the rules, by age); managers and teamleads; machines; findings to decide, the highest level first; messages', () => {
    const rows = inbox(n)
    expect(rows.map(r => r.key)).toEqual(['approval:a1', 'approval:a2', 'stopped:s1', 'gate:g1', 'message:q1', 'message:v1', 'gate:g2', 'message:q2', 'lead:i1', 'manager:p2', 'sign_in:m:claude', 'quota:m:claude', 'cut_off:far@120000', 'failing:m', 'findings:r1', 'findings:r2', 'findings:r3', 'message:m1', 'message:m2'])
    expect([...new Set(rows.map(r => r.group))]).toEqual([...GROUPS])
    expect(rows.find(r => r.key === 'gate:g1')!.since).toBe(60_000)
  })
})
