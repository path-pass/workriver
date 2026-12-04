// What a line says of an agent or an intent, from its row (page.md 5.3's table; README 5.2's
// table), as a key of the projects' dictionary and its values: the words are the
// dictionaries'. Only the rows the record itself gives are here: the rest need parts no
// answer carries yet (sources.ts).
import type { Agent, Intent, Team } from '../api/types'

/** The colour role of a line's state: a state's colour, or none. Violet only where the user acts. */
export type Tone = 'neutral' | 'amber' | 'hold' | 'you' | 'water'

export interface Said {
  key: string
  values?: Record<string, string | number>
  tone: Tone
}

/** A manager's or a teamlead's line state (5.3, the rows its row gives): the first that holds. */
export function agentLine(a: Agent | null): Said {
  if (!a) return { key: 'agent.none', tone: 'neutral' }
  switch (a.state) {
    case 'closed':
      // absent-part: who closed it, "closed by you / by its teamlead / by workriver" (GET /api/agents, R24 widened; A4)
      return { key: 'agent.closed', tone: 'neutral' }
    case 'starting':
      return { key: 'agent.starting', tone: 'amber' }
    case 'lost':
      return { key: 'agent.lost', values: { since: a.state_since_ms }, tone: 'hold' }
    case 'stopped':
      return a.start_error ? { key: 'agent.stoppedWhy', values: { why: a.start_error }, tone: 'neutral' } : { key: 'agent.stopped', tone: 'neutral' }
    case 'waiting_quota':
      return { key: 'agent.quota', values: { until: a.quota_until ?? '' }, tone: 'neutral' }
    case 'blocked':
      return { key: 'agent.blocked', tone: 'you' }
    case 'working':
      return a.turn !== null ? { key: 'agent.workingTurn', values: { turn: a.turn }, tone: 'amber' } : { key: 'agent.working', tone: 'amber' }
    case 'idle':
      return { key: 'agent.idle', values: { since: a.state_since_ms }, tone: 'neutral' }
  }
}

/** Whether a manager's line offers "start again" (W6): it is closed or stopped, or there is none. */
export function managerStartable(a: Agent | null): boolean {
  return !a || a.state === 'closed' || a.state === 'stopped'
}

/** An intent row's state, from the row alone (README 5.1's state; 5.2's words are absent). */
export function intentLine(i: Intent): Said {
  switch (i.state) {
    case 'draft':
      return { key: 'intent.draft', tone: 'neutral' }
    case 'delegated':
      return { key: 'intent.delegated', tone: 'neutral' }
    case 'done':
      return { key: 'intent.done', tone: 'water' }
    case 'abandoned':
      return { key: 'intent.abandoned', tone: 'neutral' }
  }
}

/** The actions of a picked intent's menu (section 10), each only in the state its row allows. */
export type Act = 'edit' | 'lead' | 'delegate' | 'startAgain' | 'abandon' | 'supersede' | 'split' | 'done'

export function actsOf(i: Intent, team: Team | null | undefined, lead: Agent | null): Act[] {
  if (i.state === 'draft') return ['edit', 'lead', 'delegate', 'abandon', 'supersede']
  if (i.state !== 'delegated') return []
  const acts: Act[] = ['edit']
  // W13: a team neither finished nor stopped whose start failed, or whose teamlead is down.
  const ended = team?.state === 'finished' || team?.state === 'stopped'
  if (!ended && (team?.state === 'failed' || (lead !== null && (lead.state === 'stopped' || lead.state === 'closed' || lead.state === 'lost')))) acts.push('startAgain')
  acts.push('abandon', 'supersede', 'split')
  // W17: finished, with the manager.
  if (team?.state === 'finished') acts.push('done')
  return acts
}

/** The one action the state line itself offers (page.md 4), when the state calls for it. */
export function stateAct(i: Intent, team: Team | null | undefined, lead: Agent | null): Act | null {
  if (i.state === 'draft') return 'delegate'
  const acts = actsOf(i, team, lead)
  if (acts.includes('done')) return 'done'
  if (acts.includes('startAgain')) return 'startAgain'
  return null
}

/**
 * The rank that puts an intent between `above` and `below` (either may be none) in the order
 * (rank, no, id), in one write: one POST per act (W11). Ranks are whole numbers; where no
 * whole number lies strictly between, the tie is broken by the intent's own number.
 */
export function rankBetween(x: Pick<Intent, 'rank' | 'no' | 'id'>, above?: Pick<Intent, 'rank' | 'no' | 'id'>, below?: Pick<Intent, 'rank' | 'no' | 'id'>): number {
  const key = (r: number, i: Pick<Intent, 'no' | 'id'>) => [r, i.no, i.id] as const
  const lt = (a: readonly [number, number, string], b: readonly [number, number, string]) => a[0] !== b[0] ? a[0] < b[0] : a[1] !== b[1] ? a[1] < b[1] : a[2] < b[2]
  const fits = (r: number) => (!above || lt(key(above.rank, above), key(r, x))) && (!below || lt(key(r, x), key(below.rank, below)))
  if (!above && below) return below.rank - 1
  if (above && !below) return above.rank + 1
  if (!above || !below) return x.rank
  if (below.rank - above.rank >= 2) return above.rank + Math.floor((below.rank - above.rank) / 2)
  for (const r of [below.rank, above.rank]) if (fits(r)) return r
  return below.rank
}
