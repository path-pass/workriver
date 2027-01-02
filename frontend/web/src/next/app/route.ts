// The address in the browser's address bar, as the page's state: read on load and on back and
// forward, written by `go`. `/` goes to the last place the user was on (page.md 3.3).
import { useEffect, useState } from 'react'
import { remember } from '@/lib/storage'
import type { Message } from '../api/messages'
import { keptText } from './kept'
import { format, parse, type Address, type Right } from './address'

const LAST = 'workriver.next.last'
/** Told at each `go`, also to where the page is already. */
export const MOVED = 'workriver:address'

function here(): Address {
  return parse(window.location.pathname, window.location.search, window.location.hash)
}

/** What the right column has in front, to stay there when the middle goes on. */
export function rightNow(): Right {
  const a = here()
  return ('right' in a && a.right) || 'conversation'
}

/** The last place kept in this browser, when it is a place of this origin. */
function lastPlace(): URL | null {
  const last = keptText(LAST)
  if (!last) return null
  try {
    const u = new URL(last, window.location.origin)
    return u.origin === window.location.origin ? u : null
  } catch {
    return null
  }
}

const LED = 'workriver:led'
let notified = false
for (const moved of [MOVED, 'popstate']) window.addEventListener(moved, () => (notified = false))
/** Says what was led to. `from`: a notification led there, until the page moves. */
function led(id: string, from = false) {
  notified = from
  window.dispatchEvent(new CustomEvent(LED, { detail: id }))
}
/** Whether a notification led to where the page is: the browser would draw a ring there by what was typed last, which has nothing to do with it. */
export const fromOutside = () => notified

/** `a`, whichever finding of its task is named; a task is in the flow, whether or not the address says so. */
const anyFinding = (a: Address) => format(a.kind === 'intent' ? { ...a, finding: undefined, view: a.task !== undefined && a.view === 'flow' ? undefined : a.view } : a)

/** Goes to `a`: a new entry in the history; none for where it is already, nor for another finding of the same task, nor to `replace` what is there. */
export function go(a: Address, replace = false) {
  const url = format(a)
  if (url !== window.location.pathname + window.location.search + window.location.hash) {
    if (replace || anyFinding(a) === anyFinding(here())) window.history.replaceState(null, '', url)
    else window.history.pushState(null, '', url)
  }
  window.dispatchEvent(new Event(MOVED))
}

/**
 * The task's panel, with its thread on the right. The thread that is there already stays as it
 * is, not read again: the task's own (`#m-` and all), or its `root` opened from the channel.
 * `finding`: the one of the review's to unfold, also when it is the one named already.
 */
export function goToTask(project: string, t: { id: string; intent: string; root?: string; finding?: string }) {
  toTask(project, t)
  if (t.finding !== undefined) led(t.finding)
}

function toTask(project: string, t: { id: string; intent: string; root?: string; finding?: string }) {
  const a = here()
  const shown = { view: undefined, agent: undefined, right: undefined, finding: t.finding }
  if (a.kind === 'intent' && a.intent === t.intent) {
    if (a.task === t.id && a.talk === undefined) return go({ ...a, ...shown })
    if (a.thread !== undefined && a.thread === t.root) return go({ ...a, ...shown, task: t.id, talk: 'channel' })
  }
  go({ kind: 'intent', project, intent: t.intent, task: t.id, finding: t.finding })
}

/**
 * A view of an intent: the flow, an agent's output, a commit of a line's code. In the intent that is
 * shown now the middle alone changes: its task stays picked, with the finding that is unfolded, and
 * the right column stays as it is; so it is there again, back at the flow.
 */
export function goToView(to: Address) {
  const a = here()
  go(to.kind === 'intent' && a.kind === 'intent' && a.intent === to.intent ? { ...a, line: undefined, commit: undefined, agent: undefined, ...to } : to)
}

/**
 * A message where it is, at it (page.md 7.2). In the project or the intent the middle shows now,
 * the middle stays as it is and the right alone changes; else that place is opened.
 * `own`: the task whose own thread it is in, whose panel is opened with the intent.
 */
export function goToMessage({ id, project, place: { channel, root } }: Pick<Message, 'id' | 'project' | 'place'>, own?: string) {
  const a = here()
  const thread = root ?? undefined
  if (channel.kind === 'project') return go({ ...(a.kind === 'project' && a.project === project ? a : { kind: 'project', project }), thread, message: id, right: undefined })
  const to: Extract<Address, { kind: 'intent' }> = a.kind === 'intent' && a.intent === channel.id ? a : { kind: 'intent', project, intent: channel.id, task: own }
  const itsOwn = own !== undefined && to.task === own
  go({ ...to, thread: itsOwn ? undefined : thread, message: id, talk: to.task === undefined || itsOwn ? undefined : 'channel', right: undefined })
}

/** What the page of one thing is of: a gate's `task`, or its message, and that message (a gate's card) where it is. */
export interface Answerable { project: string; intent?: string; task?: string; card: string; thread?: string }

/** A message as what the page is of. */
export const answerable = ({ id, project, place: { channel, root } }: Pick<Message, 'id' | 'project' | 'place'>): Answerable =>
  ({ project, intent: channel.kind === 'intent' ? channel.id : undefined, card: id, thread: root ?? undefined })

/** The page of one thing, in the middle, the conversation beside it at its card. `right`: what was there stays in front. `replace`: the address of that page, put right. `outside`: from a notification. */
export function goToAnswer({ project, intent, task, card, thread }: Answerable, { right, replace, outside }: { right?: Right; replace?: boolean; outside?: boolean } = {}) {
  const at = { project, view: 'answer', of: card, message: card, right } as const
  // A gate's conversation is its own thread, by its task.
  go(intent === undefined ? { kind: 'project', ...at, thread } : { kind: 'intent', intent, ...at, task, thread: task === undefined ? thread : undefined }, replace)
  if (!replace) led(task ?? card, outside)
}

/** The project's schedules, at `schedule`, also when that is the one named already; the conversation stays as it is. `outside`: from a notification. */
export function goToSchedule(project: string, schedule: string, outside = false) {
  const a = here()
  go({ ...(a.kind === 'project' && a.project === project ? a : { kind: 'project', project }), view: 'schedules', schedule })
  led(schedule, outside)
}

/** `then`, each time something led to `id`, a finding, a schedule or what a page is of, whether or not the address changed by it. */
export function useLedTo(id: string, then: () => void) {
  useEffect(() => {
    const on = (e: Event) => (e as CustomEvent<string>).detail === id && then()
    window.addEventListener(LED, on)
    return () => window.removeEventListener(LED, on)
  })
}

/** The same place with no message named: its conversation opens at the newest (a new entry). */
export function unnamed() {
  const a = here()
  if ('message' in a && a.message !== undefined) go({ ...a, message: undefined })
}

/** The address now; `/` becomes the last place, once. */
export function useAddress(): Address {
  const [a, setA] = useState<Address>(() => {
    const now = here()
    if (now.kind === 'home') {
      const u = lastPlace()
      if (u) {
        const back = parse(u.pathname, u.search, u.hash)
        if (back.kind !== 'home' && back.kind !== 'unknown' && back.kind !== 'sign-in') {
          window.history.replaceState(null, '', format(back))
          return back
        }
      }
    }
    return now
  })
  useEffect(() => {
    const read = () => setA(here())
    window.addEventListener('popstate', read)
    window.addEventListener(MOVED, read)
    return () => {
      window.removeEventListener('popstate', read)
      window.removeEventListener(MOVED, read)
    }
  }, [])
  useEffect(() => {
    if (a.kind !== 'home' && a.kind !== 'unknown' && a.kind !== 'sign-in') remember(LAST, format(a))
  }, [a])
  return a
}
