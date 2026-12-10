// The one timer of the page's shown times (page.md 21.4, "idle cost is designed in"): a time
// that is shown ("2nd in line · 3 min", "in progress · 2 min") is redrawn once a minute, by
// one timer for the whole page, and only while something that shows one is drawn and the page
// is visible. Nothing runs otherwise. The times decide nothing (14.3).
import { useSyncExternalStore } from 'react'

const STEP = 60_000

let now = Date.now()
const shown = new Set<() => void>()
let timer: ReturnType<typeof setTimeout> | undefined

function tick() {
  now = Date.now()
  for (const f of shown) f()
  schedule()
}

/** The next tick at the next whole minute, while something shows a time and the page is visible. */
function schedule() {
  clearTimeout(timer)
  timer = undefined
  if (shown.size === 0 || document.visibilityState === 'hidden') return
  timer = setTimeout(tick, STEP - (Date.now() % STEP))
}

let watching = false
function subscribe(f: () => void) {
  if (!watching) {
    watching = true
    // Shown again, the times are drawn as they are now, and the timer goes on; hidden, it stops.
    document.addEventListener('visibilitychange', () => (document.visibilityState === 'hidden' ? schedule() : tick()))
  }
  shown.add(f)
  if (Date.now() - now >= STEP) tick()
  else if (timer === undefined) schedule()
  return () => {
    shown.delete(f)
    if (shown.size === 0) schedule()
  }
}

const still = () => () => {}

/** Redraws the caller once a minute while it is drawn and `shows` a time; the time of the last tick. */
export function useMinute(shows: boolean): number {
  const read = () => now
  return useSyncExternalStore(shows ? subscribe : still, read, read)
}

/** Whether the page's timer is running (for the tests of idle cost). */
export const ticking = () => timer !== undefined
