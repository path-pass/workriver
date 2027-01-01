// An agent's line (page.md 5.3): what it says, in which colour, and the user's actions on it,
// by the row of 5.3's table the service decided (`situation.row`); the page maps the row to
// words and decides no row again. Beside any row: that its harness cannot be used (5.3 rows 12,
// 12a: the state as last stated, the reason beside it, decided by the user 2026-12-09). Under
// any row: what waits for it, the user's stops and closes, its previous run's leftovers.
// Words are keys of the `next.agents` dictionary; a time value is milliseconds, written out
// where it is drawn.
import { visible, visibleStrict } from '@/content/visible'
import type { Agent, Cause, Machine, Order, TaskRow } from '../api/wire'
import type { Tone } from '../projects/words'

export interface Words {
  key: string
  values?: Record<string, string | number | Cause>
}

/** A time on a line: the hour today, else the day. */
export function shortTime(ms: number, lang: string, now = Date.now()): string {
  const d = new Date(ms)
  const today = new Date(now).toDateString() === d.toDateString()
  return new Intl.DateTimeFormat(lang, today ? { timeStyle: 'short' } : { dateStyle: 'medium' }).format(d)
}

/**
 * Words' values written out: `since` (milliseconds) by `shortTime`, any other number as it is, a
 * reason by `cause` (text.ts). Each text is made visible here and the sentence is not, which would
 * show the marks round a `command` (U+2068, U+2069) that keep its direction from what stands beside it.
 */
export function written(values: Words['values'], lang: string, cause: (c: Cause) => string): Record<string, string | number> | undefined {
  if (!values) return undefined
  const one = (k: string, v: string | number | Cause) =>
    typeof v === 'number' ? (k === 'since' ? shortTime(v, lang) : v)
    : typeof v === 'object' ? visible(cause(v))
    : k === 'command' ? `\u2068${visibleStrict(v)}\u2069` : visible(v)
  return Object.fromEntries(Object.entries(values).map(([k, v]) => [k, one(k, v)]))
}

/** The user's actions on a line: stop the turn, close, start again, end processes (rows 1 to 3 and 5). */
export type Act = 'stop' | 'close' | 'startAgain' | 'endProcesses'

export interface Line {
  /** The state in words; none for a role never started (start number 0: decision 186). */
  says: Words | null
  tone: Tone
  acts: Act[]
  /** A sentence where a worker has no button (rows 6 and 11). */
  note: Words | null
  /** The close that is closing it (row 4), as the user's orders give it. */
  closing: Order | null
}

/** Who closed it, for row 6: the agent's name when an agent did. */
export type NameOf = (agent: string) => string

/** The service gives the state row and whether the caller may start the agent again. */
export function line(a: Agent, nameOf: NameOf, machines?: Machine[]): Line {
  const l = state(a, nameOf, machines)
  // Where "start again" would be: why its machine's removal rules it out, and the way out.
  return a.removed_machine ? { ...l, note: { key: `note.${a.role}Removed`, values: { machine: a.removed_machine } } } : l
}

function state(a: Agent, nameOf: NameOf, machines?: Machine[]): Line {
  const s = a.situation
  const base = { note: null, closing: null }
  const restart: Act[] = a.start_again ? ['startAgain'] : []
  switch (s.row) {
    case 'close_unanswered':
      return { ...base, says: { key: 'row.closeUnanswered' }, tone: 'hold', acts: ['endProcesses'] }
    case 'close_harness_runs':
      return { ...base, says: { key: 'row.closeHarnessRuns' }, tone: 'hold', acts: ['endProcesses'] }
    case 'close_not_up':
      return { ...base, says: { key: 'row.closeNotUp' }, tone: 'hold', acts: ['endProcesses'] }
    case 'closing':
      return {
        ...base,
        says: { key: a.state === 'starting' ? 'row.closingWhenStarted' : 'row.closing' },
        tone: 'amber',
        acts: [],
        closing: a.orders?.find(o => o.kind === 'close') ?? null,
      }
    case 'closed_running':
      return { ...base, says: { key: 'row.closedRunning', values: { count: s.running } }, tone: 'hold', acts: [...restart, 'endProcesses'] }
    case 'closed': {
      const note = a.role === 'worker' ? { key: 'note.staysClosed' } : null
      const acts = restart
      if (s.by === null) return { ...base, says: null, tone: 'neutral', acts, note }
      const says =
        s.by.kind === 'user'
          ? { key: 'row.closedByYou' }
          : s.by.kind === 'workriver'
            ? { key: 'row.closedByWorkriver' }
            : a.role === 'worker'
              ? { key: 'row.closedByLead' }
              : { key: 'row.closedBy', values: { who: nameOf(s.by.agent) } }
      return { ...base, says, tone: 'neutral', acts, note }
    }
    case 'machine_removed':
      return { ...base, says: { key: 'row.machineRemoved' }, tone: 'neutral', acts: [], note: a.role === 'worker' ? { key: 'note.staysClosed' } : null }
    case 'starting':
      return { ...base, says: { key: 'row.starting' }, tone: 'amber', acts: ['close'] }
    case 'unanswered':
      return { ...base, says: { key: 'row.unanswered' }, tone: 'hold', acts: ['close'] }
    case 'harness_runs':
      return { ...base, says: { key: 'row.harnessRuns' }, tone: 'hold', acts: ['close'] }
    case 'lost':
      return { ...base, says: { key: 'row.lost', values: { since: a.state_since_ms } }, tone: 'hold', acts: ['close'] }
    case 'stopped':
      return {
        ...base,
        says: a.harness_error
          ? { key: `row.${a.harness_error}`, values: { agent: a.name, machine: a.stopped_on ?? machineName(a, machines), harness: a.harness! } }
          : a.start_error && a.stopped_on ? { key: 'row.stoppedOn', values: { machine: a.stopped_on, why: a.start_error } }
          : a.start_error ? { key: 'row.stoppedWhy', values: { why: a.start_error } } : { key: 'row.stopped' },
        tone: 'neutral',
        acts: [...restart, 'close'],
        note: a.role === 'worker' ? { key: 'note.leadCanResume' } : null,
      }
    case 'blocked':
      return { ...base, says: { key: 'row.blocked' }, tone: 'you', acts: ['stop', 'close'] }
    case 'working':
      return { ...base, says: { key: 'row.workingTurn', values: { turn: a.turn } }, tone: 'amber', acts: ['stop', 'close'] }
    case 'idle':
      return { ...base, says: idle(a), tone: 'neutral', acts: ['close'] }
    default:
      // The service's own rows: one it does not send is its fault, thrown to the row's boundary.
      throw new Error(`an agent's row the service does not send: ${(s satisfies never as { row: string }).row}`)
  }
}

/**
 * An idle agent, in its line and in its task's panel: since when, and how many commands its harness
 * runs in the background, with the first one's text but where it is not `named` (the live region).
 */
export function idle(a: Agent, named = true): Words {
  const values = { since: a.state_since_ms }
  if (!a.background) return { key: 'row.idle', values }
  const { text: command, count } = a.background
  const key = count === 1 ? 'row.idleOne' : 'row.idleMany'
  return named ? { key: `${key}Named`, values: { ...values, count, command } } : { key, values: { ...values, count } }
}

/** Beside the state: that its harness cannot be used, why and since when (rows 12, 12a). */
export function unusable(a: Agent): (Words & { tone: Tone }) | null {
  if (a.unusable_reason === null || a.unusable_since_ms === null) return null
  const values = { since: a.unusable_since_ms }
  // A reason the harness states: the two the page has words for, any other as it came.
  if (a.unusable_reason === 'quota') return { key: 'beside.quota', values, tone: 'neutral' }
  if (a.unusable_reason === 'sign_in') return { key: 'beside.signIn', values, tone: 'you' }
  return { key: 'beside.other', values: { ...values, reason: a.unusable_reason }, tone: 'hold' }
}

const machineName = (a: Agent, machines?: Machine[]) => machines?.find(m => m.id === a.machine)?.name ?? a.machine!

/** Beside the state: that its machine is cut off, since when, under any row; by its name where the row names another, the one its start stopped on. */
export function cutOff(a: Agent, machines?: Machine[]): (Words & { tone: Tone }) | null {
  if (a.cut_off_ms === undefined) return null
  if (a.stopped_on !== undefined) return { key: 'beside.cutOffNamed', values: { machine: machineName(a, machines), since: a.cut_off_ms }, tone: 'hold' }
  return { key: 'beside.cutOff', values: { since: a.cut_off_ms }, tone: 'hold' }
}

/** How long a begun message may stay unconfirmed before the line hints "may be stuck" (decision 149: the manager's estimate). */
export const STUCK_AFTER_MS = 30_000

/** What waits for it, under the line (5.3's second table): the message it is held at, and how many wait. */
export interface Held {
  message: string
  /** When it was begun, in milliseconds. */
  since: number
  /** How many wait behind it. */
  behind: number
}

export function held(a: Agent): Held | null {
  const h = a.waits?.held
  if (!h || h.since === null) return null
  return { message: h.message, since: Date.parse(h.since), behind: a.waits!.waiting }
}

/** How many wait for it, when it is not held (a held line says how many wait behind it). */
export function waitingCount(a: Agent): number {
  return a.waits?.waiting ?? 0
}

/** What the role says: teamlead, worker, blind worker. */
export function roleKey(a: Agent): string {
  return a.blind !== null ? 'role.blind' : `role.${a.role}`
}

/** The list's order: the teamlead first, then the workers by name. */
export function listed(agents: Agent[]): Agent[] {
  const rank = (a: Agent) => (a.role === 'worker' ? 1 : 0)
  return [...agents].sort((x, y) => rank(x) - rank(y) || x.name.localeCompare(y.name) || x.id.localeCompare(y.id))
}

/** Whether the start an order was for still runs, as far as is known, and can be reached: only then is a stop with no result under way. Its record may stay without one for good (delivery.md 8). */
function runs(a: Agent, o: Order): boolean {
  const rows: Agent['situation']['row'][] = ['working', 'blocked', 'idle', 'closing']
  return a.generation === o.generation && a.cut_off_ms === undefined && rows.includes(a.situation.row)
}

/** An order's words (section 9): its reason's where it ended with one, else its word, by its kind where it took effect (a stop "stop sent", a close "closed"). A stop with no result yet is "stopping…" while its agent `runs`. */
export function orderWords(a: Agent, o: Order): { reason: string | null; word: string } {
  const stopping = o.kind === 'stop' && runs(a, o) && (o.word === 'not_delivered' || o.word === 'in_progress')
  const word = stopping ? 'order.stopping' : o.word === 'took_effect' ? `order.${o.kind === 'stop' ? 'stopped' : 'closed'}.took_effect` : `order.word.${o.word}`
  const ended = o.word === 'not_delivered_ended' || o.word === 'did_not_take_effect'
  return { reason: ended && o.reason ? `order.reason.${o.reason}` : null, word }
}

/**
 * How the user's last stop or close ended, when it did not do what was asked: "not done", or
 * the turn to stop had ended by itself, which is no failure. `past`: those that had ended before
 * the user's last act on the line, whose outcome goes with it.
 */
export function outcome(a: Agent, past: ReadonlySet<string>): { kind: 'not_done' | 'turn_ended'; order: Order } | null {
  // The service gives them by the number they were written with.
  const order = a.orders?.at(-1)
  if (!order || past.has(order.id)) return null
  if (order.word === 'not_delivered_ended' && order.reason === 'turn_ended') return { kind: 'turn_ended', order }
  return order.word === 'not_delivered_ended' || order.word === 'did_not_take_effect' ? { kind: 'not_done', order } : null
}

/** Whether a stop or a close waits because the agent cannot be reached now. */
export function unreached(a: Agent, o: Order): boolean {
  const silent: Agent['situation']['row'][] = ['close_unanswered', 'close_harness_runs', 'close_not_up', 'unanswered', 'harness_runs', 'lost']
  return o.word === 'not_delivered' && (a.cut_off_ms !== undefined || silent.includes(a.situation.row))
}

/**
 * The task an agent's output names at its top (the manager's decision E): a blind worker's one
 * task whatever its state; else the intent's task this agent is doing; else none.
 */
export function itsTask(a: Agent, tasks: TaskRow[]): TaskRow | null {
  if (a.blind) return tasks.find(x => x.id === a.blind) ?? null
  return tasks.find(x => x.agent === a.id && x.state === 'doing') ?? null
}
