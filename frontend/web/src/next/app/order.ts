// The order of "needs you", kept above the columns (page.md 5.4): the list as it was opened, with
// what came since in its place. By it a page of one thing says which comes next, whether or not the
// list is on the screen.
import { createContext, useCallback, useMemo, useReducer, useState, useSyncExternalStore } from 'react'
import { inbox, type InboxRow } from '../attention/select'
import { inConversation, type AllNeeds } from '../attention/shared'
import { useOutboxes } from '../chat/outbox'
import type { Answers } from '../intents/detail/answers'
import { useKept } from '../lib/kept'

/** What the page of a row is of (`answerOf`); none for a row that is dealt with elsewhere. */
function pageOf(r: InboxRow): string | undefined {
  switch (r.kind) {
    case 'gate': return r.gate.task
    case 'approval': return r.approval.approval.card
    case 'question': return r.question.message
    case 'rules': return r.rules.message
    case 'message': return inConversation(r) || r.message.record?.kind === 'schedule_suggestion' ? undefined : r.message.id
  }
}

const NONE: ReadonlySet<string> = new Set()

/** `of`: what the page that is open is of. */
export function useOrder(needs: AllNeeds | undefined, { sent, drafts }: Pick<Answers, 'sent' | 'drafts'>, of: string | undefined) {
  const now = useMemo(() => needs && inbox(needs), [needs])
  const [opening, again] = useReducer((n: number) => n + 1, 0)
  const kept = useKept(now, r => r.key, opening)
  // What was answered here and is still read as waiting, by what its page is of. Once that is read the
  // needs say it themselves, and a row that comes again is another matter.
  const [here, setHere] = useState(NONE)
  const mark = useCallback((of: string, answered: boolean) => setHere(h => (h.has(of) === answered ? h : new Set(answered ? [...h, of] : [...h].filter(x => x !== of)))), [])
  const unread = [...here].filter(of => now?.some(r => pageOf(r) === of && !(r.kind === 'approval' && r.approval.answering)))
  if (now && unread.length < here.size) setHere(new Set(unread))

  const outboxes = useOutboxes()
  // A question's draft is its card's id, with the opening after the first.
  const posted = useSyncExternalStore(outboxes.subscribe, outboxes.answers).split(/ |:\d+/)
  /** Whether an answer to it is given and not yet confirmed: held, on its way, or not read. */
  const quiet = (r: InboxRow) => {
    if (r.kind !== 'gate') return here.has(pageOf(r) ?? '') || (r.kind === 'approval' && r.approval.answering) || (r.kind === 'question' && posted.includes(r.question.message))
    const step = sent[r.gate.task]?.delivery.step
    // What was written goes once its answer is accepted (answers.ts).
    return step === 'pending' || step === 'sending' || step === 'unknown' || (step === 'recorded' && !drafts.has(r.gate.task))
  }
  const all = kept.all()
  const open = all.findIndex(l => pageOf(l.row) === of)
  const opened = of === undefined ? undefined : all[open]
  // The list takes in the one whose page is opened.
  if (opened && kept.came.includes(opened.row.key)) kept.take(opened.row.key)
  const waiting = [...all.slice(open + 1), ...all.slice(0, Math.max(open, 0))].flatMap(l => (l.settled || quiet(l.row) || pageOf(l.row) === undefined ? [] : [l.row]))
  const over = of !== undefined && (!opened || opened.settled || quiet(opened.row) || opened.row.kind === 'message')
  return {
    shown: kept.shown,
    /** How many came since the list was opened, and are not in it. */
    came: kept.came.length,
    /** The list is opened anew. */
    again,
    /** The user marked a message as read in the list. */
    settle: kept.settle,
    quiet,
    /** What the page that is open is of was answered there, or waits again. */
    mark,
    /** Whether what the page `of` is of waits for the user's answer. */
    waits: (of: string) => now?.some(r => r.kind !== 'message' && pageOf(r) === of && !quiet(r)) === true,
    /** The row whose page is open. */
    opened: opened?.row.key,
    /** Where "Next" leads, once nothing is left to do on the page that is open. */
    next: over ? (waiting.find(r => r.kind !== 'message') ?? waiting[0]) : undefined,
  }
}
export type Order = ReturnType<typeof useOrder>

export const OrderContext = createContext<Order | null>(null)
