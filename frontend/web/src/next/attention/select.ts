// The rows of "needs you" and their groups (page.md 7.2), from the page's one read of what waits.
// Of the present page's attention/select.ts: its groups and their order. What it lists and the
// new model does not have (chores, merges, a commit of no task, a task's discussion, a machine's
// load) is not here.
import type { Message, Needs } from '../api/messages'
import type { AllNeeds } from './shared'

export const GROUPS = ['blocking', 'seats', 'machines', 'decisions', 'messages'] as const
export type Group = (typeof GROUPS)[number]

/** The data service's log where the installer set it up (packaging/install.sh): it writes it to its standard error. */
export const LOG = 'journalctl --user -u workriver-data'

export type InboxRow = {
  /** The row's own, as long as its thing waits. */
  key: string
  group: Group
  /** Since when it has waited, in milliseconds. */
  since: number
} & (
  | { kind: 'approval'; approval: Needs['approvals'][number] }
  | { kind: 'stopped'; stopped: Needs['stopped'][number] }
  | { kind: 'gate'; gate: Needs['gates'][number] }
  | { kind: 'question'; question: Needs['questions'][number] }
  | { kind: 'rules'; rules: Needs['rules'][number] }
  | { kind: 'lead'; lead: Needs['leads'][number] }
  | { kind: 'manager'; manager: Needs['managers'][number] }
  | { kind: 'cut_off'; machine: Needs['cut_off'][number] }
  | { kind: 'sign_in'; signIn: Needs['sign_in'][number] }
  | { kind: 'quota'; quota: Needs['quota'][number] }
  | { kind: 'failing'; failing: NonNullable<Needs['failing']> }
  | { kind: 'findings'; findings: Needs['findings'][number] }
  | { kind: 'message'; message: Message }
)

const oldest = (a: InboxRow, b: InboxRow) => a.since - b.since

/** Every row, group after group in the order they are drawn. */
export function inbox(n: AllNeeds): InboxRow[] {
  return [
    // Blocking: an agent that asks comes first, then one that stopped, then what only the user can do.
    ...n.approvals.map((x): InboxRow => ({ key: `approval:${x.approval.id}`, group: 'blocking', since: Date.parse(x.since), kind: 'approval', approval: x })).sort(oldest),
    ...n.stopped.map((x): InboxRow => ({ key: `stopped:${x.task}`, group: 'blocking', since: x.since_ms, kind: 'stopped', stopped: x })).sort(oldest),
    ...[
      ...n.gates.map((x): InboxRow => ({ key: `gate:${x.task}`, group: 'blocking', since: Date.parse(x.since), kind: 'gate', gate: x })),
      ...n.questions.map((x): InboxRow => ({ key: `message:${x.message}`, group: 'blocking', since: Date.parse(x.since), kind: 'question', question: x })),
      ...n.rules.map((x): InboxRow => ({ key: `message:${x.message}`, group: 'blocking', since: Date.parse(x.since), kind: 'rules', rules: x })),
    ].sort(oldest),
    // What is decided there reaches no one until a teamlead runs, nor what is told a manager.
    ...[
      ...n.leads.map((x): InboxRow => ({ key: `lead:${x.intent}`, group: 'seats', since: x.since_ms, kind: 'lead', lead: x })),
      ...n.managers.map((x): InboxRow => ({ key: `manager:${x.project}`, group: 'seats', since: x.since_ms, kind: 'manager', manager: x })),
    ].sort(oldest),
    ...[
      // Cut off again it is a row of its own beside the settled one.
      ...n.cut_off.map((x): InboxRow => ({ key: `cut_off:${x.machine}@${x.since_ms}`, group: 'machines', since: x.since_ms, kind: 'cut_off', machine: x })),
      ...n.sign_in.map((x): InboxRow => ({ key: `sign_in:${x.machine}:${x.harness}`, group: 'machines', since: x.since_ms, kind: 'sign_in', signIn: x })),
      ...n.quota.map((x): InboxRow => ({ key: `quota:${x.machine}:${x.harness}`, group: 'machines', since: x.since_ms, kind: 'quota', quota: x })),
      ...(n.failing ? [n.failing] : []).map((x): InboxRow => ({ key: `failing:${x.machine}`, group: 'machines', since: x.since_ms, kind: 'failing', failing: x })),
    ].sort(oldest),
    // The highest open level first.
    ...n.findings.map((x): InboxRow & { top: number } => ({ key: `findings:${x.task}`, group: 'decisions', since: Date.parse(x.since), kind: 'findings', findings: x, top: x.open.findIndex(k => k > 0) })).sort((a, b) => a.top - b.top || oldest(a, b)),
    // By conversation, oldest first inside one: the order they are read in (21.2 rule 4).
    ...n.messages.map((x): InboxRow => ({ key: `message:${x.id}`, group: 'messages', since: Date.parse(x.created_at), kind: 'message', message: x })),
  ]
}
