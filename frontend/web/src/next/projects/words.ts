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
      // Start 0, a role's row never started: no state word, only its count of starts
      // (page.md 5.3 row 6; decision 186).
      if (a.generation === 0) return { key: 'agent.starts', values: { n: 0 }, tone: 'neutral' }
      // absent-part: who closed it, "closed by you / by its teamlead / by workriver" (GET /api/agents, R12; A4)
      return { key: 'agent.closed', tone: 'neutral' }
    case 'starting':
      return { key: 'agent.starting', tone: 'amber' }
    case 'lost':
      return { key: 'agent.lost', values: { since: a.state_since_ms }, tone: 'hold' }
    case 'stopped':
      return a.start_error ? { key: 'agent.stoppedWhy', values: { why: a.start_error }, tone: 'neutral' } : { key: 'agent.stopped', tone: 'neutral' }
    case 'blocked':
      return { key: 'agent.blocked', tone: 'you' }
    case 'working':
      return a.turn !== null ? { key: 'agent.workingTurn', values: { turn: a.turn }, tone: 'amber' } : { key: 'agent.working', tone: 'amber' }
    case 'idle':
      return { key: 'agent.idle', values: { since: a.state_since_ms }, tone: 'neutral' }
  }
}

/** What is shown beside the state (page.md 5.3 rows 12, 12a): that its harness cannot be used now, why and since when. */
export function agentFact(a: Agent | null): Said | null {
  if (!a?.unusable_reason || a.unusable_since_ms === null) return null
  const values = { since: a.unusable_since_ms }
  return a.unusable_reason === 'quota' ? { key: 'agent.quota', values, tone: 'neutral' } : { key: 'agent.signIn', values, tone: 'you' }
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
 * the service lists them, (rank, no, id): W11's contract is one write that sets one intent's
 * rank to a whole number (permissions.md W11; work::rank_intent). Null when no whole number
 * can: two neighbours share a rank and the intent's own number does not fall between theirs.
 * Then nothing is sent and the row says so: the page never reports a place it did not get.
 */
export function rankFor(x: Pick<Intent, 'rank' | 'no' | 'id'>, above?: Pick<Intent, 'rank' | 'no' | 'id'>, below?: Pick<Intent, 'rank' | 'no' | 'id'>): number | null {
  type K = Pick<Intent, 'rank' | 'no' | 'id'>
  const lt = (a: K, b: K) => (a.rank !== b.rank ? a.rank < b.rank : a.no !== b.no ? a.no < b.no : a.id < b.id)
  const fits = (rank: number) => {
    const at = { ...x, rank }
    return (!above || lt(above, at)) && (!below || lt(at, below))
  }
  if (!above && !below) return x.rank
  if (!below) return above!.rank + 1
  if (!above) return below.rank - 1
  if (below.rank - above.rank >= 2) return above.rank + Math.floor((below.rank - above.rank) / 2)
  for (const r of [above.rank, below.rank]) if (fits(r)) return r
  return null
}
