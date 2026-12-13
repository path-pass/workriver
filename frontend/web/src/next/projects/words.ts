// What a line says of an intent, from its row (README 5.2's table), as a key of the projects'
// dictionary and its values: the words are the dictionaries'. An agent's line is
// agents/line.ts's (page.md 5.3).
import type { Agent, Intent, Team } from '../api/wire'

/** The colour role of a line's state: a state's colour, or none. Violet only where the user acts. */
export type Tone = 'neutral' | 'amber' | 'hold' | 'you' | 'water'

export interface Said {
  key: string
  values?: Record<string, string | number>
  tone: Tone
}

/** Whether a manager's line offers "start again" (W6): it is closed or stopped. */
export function managerStartable(a: Agent): boolean {
  return a.state === 'closed' || a.state === 'stopped'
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
    default:
      throw new Error(`an intent state the service does not send: ${i.state satisfies never}`)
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
 * The whole rank that puts `x` between `above` and `below` (either may be none) in a list the
 * service orders by `lt`, its rank first: W11 and W18's contract is one write that sets one
 * row's rank to a whole number (permissions.md W11, W18). Null when no whole number can: two
 * neighbours share a rank and `x`'s next key does not fall between theirs. Then nothing is sent
 * and the row says so: the page never reports a place it did not get.
 */
export function rankAmong<K extends { rank: number }>(x: K, lt: (a: K, b: K) => boolean, above?: K, below?: K): number | null {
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

type IntentKey = Pick<Intent, 'rank' | 'no' | 'id'>

/** An intent's place among its project's in the order the service lists them, (rank, no, id): `rankAmong`'s. */
export function rankFor(x: IntentKey, above?: IntentKey, below?: IntentKey): number | null {
  return rankAmong(x, (a, b) => (a.rank !== b.rank ? a.rank < b.rank : a.no !== b.no ? a.no < b.no : a.id < b.id), above, below)
}
