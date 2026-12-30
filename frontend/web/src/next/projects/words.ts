// Presentation of the state the service chose (page.md 4).
import type { Cause, Intent, IntentAct, Shown } from '../api/wire'
import type en from '@/i18n/next/projects/en'
import { shortTime } from '../agents/line'

export type Tone = 'neutral' | 'amber' | 'hold' | 'you' | 'water'
export type Act = IntentAct

interface Said {
  key: keyof typeof en.intent
  values?: Record<string, string>
  tone: Tone
  button?: Act
}

export function words(s: Shown, lang: string, cause: (c: Cause) => string): Said {
  switch (s.word) {
    case 'abandoned':
    case 'draft':
    case 'waiting_to_start':
    case 'under_way':
      return { key: s.word, tone: 'neutral' }
    case 'cut_off':
      return { key: s.word, values: { since: shortTime(s.since_ms, lang) }, tone: 'hold' }
    case 'done':
      return { key: s.word, tone: 'water', button: 'reopen' }
    case 'close_in_progress':
      return { key: s.word, tone: 'amber' }
    case 'start_failed':
      return { key: s.word, values: { reason: cause(s.reason) }, tone: 'hold', button: 'start_again' }
    case 'needs_you':
      return { key: s.word, tone: 'you' }
    case 'teamlead_closed':
      return {
        key: s.by.kind === 'user' ? 'closedByYou' : s.by.kind === 'workriver' ? 'closedByWorkriver' : 'closedBy',
        values: s.by.kind === 'agent' ? { who: s.by.agent } : undefined,
        tone: 'neutral', button: 'start_again',
      }
    case 'machine_removed':
      return { key: s.started ? 'teamleadMachineRemoved' : 'startMachineRemoved', tone: s.started ? 'neutral' : 'hold' }
    case 'stuck': {
      const values = s.reason === null ? undefined : { reason: cause(s.reason) }
      if (s.lead === 'stopped') return { key: values ? 'stoppedWhy' : 'stopped', values, tone: 'hold', button: 'start_again' }
      return { key: values ? 'stuckWhy' : 'stuck', values, tone: 'hold' }
    }
    case 'waiting_for_quota':
      return { key: s.word, values: { since: shortTime(s.since_ms, lang) }, tone: 'hold' }
    case 'finished':
      return { key: s.word, tone: 'water', button: 'done' }
    default:
      throw new Error(`an intent word the service does not send: ${(s satisfies never as Shown).word}`)
  }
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
