// The address in the browser's address bar, as the page's state: read on load and on back and
// forward, written by `go`. `/` goes to the last place the user was on (page.md 3.3).
import { useEffect, useState } from 'react'
import { recall, remember } from '@/lib/storage'
import { format, parse, type Address } from './address'

const LAST = 'workriver.next.last'
const MOVED = 'workriver:address'

function here(): Address {
  return parse(window.location.pathname, window.location.search, window.location.hash)
}

/** Goes to `a`: a new entry in the history, or the present one replaced. */
export function go(a: Address, replace = false) {
  const url = format(a)
  if (replace) window.history.replaceState(null, '', url)
  else window.history.pushState(null, '', url)
  window.dispatchEvent(new Event(MOVED))
}

/** The address now; `/` becomes the last place, once. */
export function useAddress(): Address {
  const [a, setA] = useState<Address>(() => {
    const now = here()
    if (now.kind === 'home') {
      const last = recall(LAST)
      if (last) {
        const u = new URL(last, window.location.origin)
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
