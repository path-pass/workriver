// What waits for the user (page.md 7.2), read once for the page (`SharedNeeds`, App.tsx) and
// taken by the "needs you" view, its sound and its notification (lesson: a shared read is read
// once). `GET /api/needs` gives everything but the messages whole and the unread
// messages' first page; the read goes on through `GET /api/unread?after=` to the end (21.2
// rule 4), one request at a time. It names every kind of what it draws (14.3): gates and findings to decide (`work`),
// requests, their answers and questions (`inputs`, `deliveries`), changes of the rules suggested (`projects`), unread messages (`chat`), sign-ins and
// quotas (`agents`, `deliveries`), machines cut off (`projects`). It is the one view that reads in a hidden tab, and only while the sound or the
// notification is on (14.3's exception): otherwise neither could tell of a row while the user
// looks elsewhere.
import { createContext, useContext, useRef } from 'react'
import { notifyWanted } from '@/attention/notice'
import { soundWanted } from '@/attention/sound'
import * as calls from '../api/calls'
import { going } from '../api/live'
import type { Needs } from '../api/messages'
import { useLive, type LiveRead } from '../api/useLive'
import { answerable, go, goToAnswer, goToMessage, goToSchedule, goToView } from '../app/route'
import type { Right } from '../app/address'
import type { InboxRow } from './select'

export const NEEDS_KINDS = ['work', 'inputs', 'deliveries', 'chat', 'agents', 'projects'] as const

/** The answer, with every unread message (the pages joined) and the names of all of them. */
export type AllNeeds = Omit<Needs, 'messages'> & { messages: Needs['messages']['items']; names: NonNullable<Needs['messages']['names']> }

export const SharedNeeds = createContext<LiveRead<AllNeeds> | null>(null)

/** The page's one read of what waits (App.tsx). */
export function useNeedsRead(): LiveRead<AllNeeds> {
  // A row that left stays in its place (lib/kept.ts), and the next answer no longer names who wrote it.
  const named = useRef<AllNeeds['names']>({})
  return useLive(
    'needs',
    NEEDS_KINDS,
    async life => {
      const first = await calls.needs()
      const messages = [...first.messages.items]
      const names = (named.current = { ...named.current, ...first.messages.names })
      for (let after = first.messages.next; after !== undefined; ) {
        going(life)
        const page = await calls.unreadAll(after)
        messages.push(...page.items)
        Object.assign(names, page.names)
        after = page.next
      }
      return { project_titles: first.project_titles, gates: first.gates, approvals: first.approvals, questions: first.questions, rules: first.rules, stopped: first.stopped, leads: first.leads, managers: first.managers, findings: first.findings, sign_in: first.sign_in, quota: first.quota, cut_off: first.cut_off, failing: first.failing, messages, names }
    },
    () => soundWanted() || notifyWanted(),
  )
}

/** The page's read: the page is put together in app/, which provides it. */
export function useNeeds(): LiveRead<AllNeeds> {
  const shared = useContext(SharedNeeds)
  if (shared === null) throw new Error('no SharedNeeds: the page is put together in app/')
  return shared
}

/** Whether a row leads to the conversation: of a merge found without the user's yes there is nothing to answer. */
export const inConversation = (r: InboxRow) => r.kind === 'message' && r.message.record?.kind === 'found_merged'

/**
 * A row, opened where its thing is dealt with: what is answered or read, on its page. `right`: what
 * stays beside it, the list when it is from there, so that several can be gone through; none from a
 * notification.
 */
export function goToNeed(r: InboxRow, right?: Right) {
  const by = right === undefined ? { outside: true } : { right }
  switch (r.kind) {
    case 'gate':
      return goToAnswer(r.gate, by)
    // The thread of these is not in the row: their page puts it into the address.
    case 'approval':
      return goToAnswer({ project: r.approval.project, intent: r.approval.intent ?? undefined, card: r.approval.approval.card }, by)
    case 'question':
      return goToAnswer({ project: r.question.project, intent: r.question.intent?.id, card: r.question.message }, by)
    case 'rules':
      return goToAnswer({ project: r.rules.project, card: r.rules.message }, by)
    case 'message': {
      const { record, project } = r.message
      // Answered where the schedules are.
      if (record?.kind === 'schedule_suggestion') return goToSchedule(project, record.id, right === undefined)
      return inConversation(r) ? goToMessage(r.message) : goToAnswer(answerable(r.message), by)
    }
    case 'stopped':
      return go({ kind: 'intent', project: r.stopped.project, intent: r.stopped.intent, task: r.stopped.task, right })
    case 'lead':
      return goToView({ kind: 'intent', project: r.lead.project, intent: r.lead.intent, view: 'agents', right })
    case 'manager':
      return go({ kind: 'project', project: r.manager.project, view: 'manager', right })
    case 'findings':
      return go({ kind: 'intent', project: r.findings.project, intent: r.findings.intent, task: r.findings.task, finding: r.findings.finding, right })
    case 'cut_off':
      return go({ kind: 'machines', machine: r.machine.machine, right })
    case 'sign_in':
      return go({ kind: 'machines', machine: r.signIn.machine, right })
    case 'quota':
      return go({ kind: 'machines', machine: r.quota.machine, right })
    case 'failing':
      return go({ kind: 'machines', machine: r.failing.machine, right })
  }
}
