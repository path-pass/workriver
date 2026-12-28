// What waits for the user (page.md 7.2), read once for the page (`SharedNeeds`, App.tsx) and
// taken by the "needs you" view, its sound and its notification (lesson: a shared read is read
// once). `GET /api/needs` gives everything but the messages whole and the unread
// messages' first page; the read goes on through `GET /api/unread?after=` to the end (21.2
// rule 4), one request at a time. It names every kind of what it draws (14.3): gates and findings to decide (`work`),
// requests and their answers (`inputs`, `deliveries`), unread messages (`chat`), sign-ins
// (`agents`), machines cut off (`projects`). It is the one view that reads in a hidden tab, and only while the sound or the
// notification is on (14.3's exception): otherwise neither could tell of a row while the user
// looks elsewhere.
import { createContext, useContext } from 'react'
import { notifyWanted } from '@/attention/notice'
import { soundWanted } from '@/attention/sound'
import * as calls from '../api/calls'
import { going } from '../api/live'
import type { Message, Needs } from '../api/messages'
import { useLive, type LiveRead } from '../api/useLive'
import type { Address } from '../app/address'
import { go } from '../app/route'
import type { InboxRow } from './select'

export const NEEDS_KINDS = ['work', 'inputs', 'deliveries', 'chat', 'agents', 'projects'] as const

/** The answer, with every unread message (the pages joined) and the names of all of them. */
export type AllNeeds = Omit<Needs, 'messages'> & { messages: Needs['messages']['items']; names: NonNullable<Needs['messages']['names']> }

export const SharedNeeds = createContext<LiveRead<AllNeeds> | null>(null)

/** The page's one read of what waits (App.tsx). */
export function useNeedsRead(): LiveRead<AllNeeds> {
  return useLive(
    'needs',
    NEEDS_KINDS,
    async life => {
      const first = await calls.needs()
      const messages = [...first.messages.items]
      const names = { ...first.messages.names }
      for (let after = first.messages.next; after !== undefined; ) {
        going(life)
        const page = await calls.unreadAll(after)
        messages.push(...page.items)
        Object.assign(names, page.names)
        after = page.next
      }
      return { project_titles: first.project_titles, gates: first.gates, approvals: first.approvals, stopped: first.stopped, leads: first.leads, managers: first.managers, findings: first.findings, sign_in: first.sign_in, cut_off: first.cut_off, messages, names }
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

/**
 * A row whose thing is dealt with in the middle, opened there. `right`: from the list, which
 * stays beside it, so that several can be gone through.
 */
export function goToNeed(r: InboxRow, right?: 'needs') {
  switch (r.kind) {
    case 'gate':
    case 'stopped': {
      const t = r.kind === 'gate' ? r.gate : r.stopped
      return go({ kind: 'intent', project: t.project, intent: t.intent, task: t.task, right })
    }
    case 'lead':
      return go({ kind: 'intent', project: r.lead.project, intent: r.lead.intent, view: 'agents', right })
    case 'manager':
      return go({ kind: 'project', project: r.manager.project, view: 'manager', right })
    case 'findings':
      return go({ kind: 'intent', project: r.findings.project, intent: r.findings.intent, task: r.findings.task, finding: r.findings.finding, right })
    case 'cut_off':
      return go({ kind: 'machines', machine: r.machine.machine, right })
    case 'sign_in':
      return go({ kind: 'machines', machine: r.signIn.machine, right })
  }
}

/** A request's card where it is, read once for its place: in its task's thread, that task's panel is beside it. */
export async function openRequest(a: Needs['approvals'][number]) {
  const { message: m } = await calls.message(a.approval.card)
  const c = m.place.channel
  // The task the row names is what its agent does now; the card may be of an earlier one.
  if (a.task !== null && c.kind === 'intent' && m.place.root !== null && (await calls.task(a.task.id)).thread_root === m.place.root)
    return go({ kind: 'intent', project: m.project, intent: c.id, task: a.task.id, message: m.id })
  goTo(m)
}

/** A message where it is: its conversation, its thread, at it. */
export function goTo(m: Message) {
  const c = m.place.channel
  const at: Address =
    c.kind === 'intent'
      ? { kind: 'intent', project: m.project, intent: c.id, thread: m.place.root ?? undefined, message: m.id }
      : { kind: 'project', project: m.project, thread: m.place.root ?? undefined, message: m.id }
  go(at)
}
