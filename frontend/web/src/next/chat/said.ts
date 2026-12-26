// What the page draws of a delivery (page.md section 9): the service computes the words and
// what stands beside them (views/said.rs), as codes; this turns them into the line's parts,
// each the dictionaries' text, and decides where a line is drawn at all (7.1).
import type { Message } from '../api/messages'
import type { Said, Word } from '../api/wire'

/** Section 9's "Look" column. */
export type Look = 'waiting' | 'unreachable' | 'ended' | 'progress' | 'effect' | 'failed' | 'unconfirmed' | 'taken'

const LOOK: Record<Word, Look> = {
  not_delivered: 'waiting',
  not_delivered_ended: 'ended',
  in_progress: 'progress',
  took_effect: 'effect',
  did_not_take_effect: 'failed',
  cannot_be_confirmed: 'unconfirmed',
  taken_back: 'taken',
}

/**
 * A waiting message keeps its hollow dot. Only an unavailable target changes its ink.
 * A place in line or a normal start is ordinary waiting (page.md 9).
 */
export function look(s: Said): Look {
  if (s.word !== 'not_delivered' || !s.beside) return LOOK[s.word]
  const b = s.beside
  switch (b.kind) {
    case 'place':
      return 'waiting'
    case 'machine_removed':
    case 'machine_cut_off':
    case 'unusable':
      return 'unreachable'
    case 'agent':
      return !b.started || b.state === 'lost' || b.state === 'stopped' || b.state === 'closed' ? 'unreachable' : 'waiting'
  }
}

/** The reasons the dictionaries have words for (section 9); any other is shown as it came. */
export const REASONS = ['turn_ended', 'request_ended', 'not_visible', 'cannot_read', 'refused', 'no_output'] as const
export type Reason = (typeof REASONS)[number]
export const known = (r: string): r is Reason => (REASONS as readonly string[]).includes(r)

/** How a message's state line is drawn: in full, quiet, or not at all (7.1). */
export type Form = 'full' | 'quiet' | 'none'

/**
 * The user's own message to an agent or a role shows its state always, in full. A message an
 * agent or the system sent to an agent shows it quiet, and only while its delivery has not
 * ended or when it ended in a failure: once it took effect it shows nothing. A reader with no
 * delivery (R24 is the user's) shows none.
 */
export function form(m: Message): Form {
  const d = m.delivery
  if (d === undefined) return 'none'
  if (m.author.kind === 'user') return 'full'
  return d.word === 'took_effect' || d.word === 'taken_back' ? 'none' : 'quiet'
}

/** Whether a time is shown beside the words: how long it waits (with its place) or is in progress. */
export function timed(s: Said): boolean {
  return (s.word === 'not_delivered' && s.beside?.kind === 'place') || s.word === 'in_progress'
}
