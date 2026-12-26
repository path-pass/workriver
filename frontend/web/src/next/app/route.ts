// The address in the browser's address bar, as the page's state: read on load and on back and
// forward, written by `go`. `/` goes to the last place the user was on (page.md 3.3).
import { useEffect, useState } from 'react'
import { remember } from '@/lib/storage'
import { keptText } from './kept'
import { format, parse, type Address } from './address'

const LAST = 'workriver.next.last'
const MOVED = 'workriver:address'

function here(): Address {
  return parse(window.location.pathname, window.location.search, window.location.hash)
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

/** Goes to `a`: a new entry in the history, or the present one replaced. */
export function go(a: Address, replace = false) {
  const url = format(a)
  if (replace) window.history.replaceState(null, '', url)
  else window.history.pushState(null, '', url)
  window.dispatchEvent(new Event(MOVED))
}

/**
 * The task's panel, with its thread on the right. The thread that is there already stays as it
 * is, not read again: the task's own (`#m-` and all), or its `root` opened from the channel.
 * `finding`: the one of the review's to unfold.
 */
export function goToTask(project: string, t: { id: string; intent: string; root?: string; finding?: string }) {
  const a = here()
  const shown = { view: undefined, agent: undefined, right: undefined, finding: t.finding }
  if (a.kind === 'intent' && a.intent === t.intent) {
    if (a.task === t.id && a.talk === undefined) return go({ ...a, ...shown })
    if (a.thread !== undefined && a.thread === t.root) return go({ ...a, ...shown, task: t.id, talk: 'channel' })
  }
  go({ kind: 'intent', project, intent: t.intent, task: t.id, finding: t.finding })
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
