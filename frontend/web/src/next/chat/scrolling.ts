// Who moves a list's view: the list itself or the reader (page.md 3.4, "Messages"). The list
// (the virtual list, and the restore of the row that was at the top when a page came above)
// moves the view only by the scroller's `scrollTo` and `scrollBy`; a scroll that ends anywhere
// else is the reader's, whatever moved it: a wheel, a touch, keys, the scrollbar dragged,
// momentum. The view is never moved while the reader moves it: a restore runs only while the
// reader is still, and once the reader moves, the restore's later moves (the virtual list
// scrolls to the row again by `scrollTo` as it measures) are dropped until it is over. The
// list's own corrections (`scrollBy`, as rows are measured above the view) still go through.

/** What of a scroller this needs. */
export type Scroller = Pick<HTMLElement, 'scrollTop' | 'scrollTo' | 'scrollBy' | 'addEventListener' | 'removeEventListener'>

/** How recent the reader's last move is for the reader to be moving the view still. */
export const MOVING_MS = 150
/** How long a restore's later moves may come: the virtual list tries for 1.2 s. */
export const HOLD_MS = 1200

export interface Scrolling {
  /** Whether the reader moved the view within the last MOVING_MS. */
  moving(): boolean
  /** Runs `f`, the list putting the view back, unless the reader is moving it. */
  restore(f: () => void): void
  /** Leaves the scroller as it was. */
  stop(): void
}

export function scrolling(el: Scroller, now: () => number = () => performance.now()): Scrolling {
  const { scrollTo, scrollBy } = el
  // Where the list last put the view, and when the reader last moved it.
  let own = el.scrollTop
  let reader = -Infinity
  // When the last restore ran.
  let restored = -Infinity
  const moving = () => now() - reader < MOVING_MS
  el.scrollTo = ((...a: Parameters<HTMLElement['scrollTo']>) => {
    if (reader > restored && now() - restored < HOLD_MS) return
    ;(scrollTo as (...a: unknown[]) => void).apply(el, a)
    own = el.scrollTop
  }) as HTMLElement['scrollTo']
  el.scrollBy = ((...a: Parameters<HTMLElement['scrollBy']>) => {
    ;(scrollBy as (...a: unknown[]) => void).apply(el, a)
    own = el.scrollTop
  }) as HTMLElement['scrollBy']
  const scrolled = () => {
    if (Math.abs(el.scrollTop - own) <= 1) return
    reader = now()
    own = el.scrollTop
  }
  el.addEventListener('scroll', scrolled, { passive: true })
  return {
    moving,
    restore(f) {
      if (moving()) return
      restored = now()
      f()
    },
    stop() {
      el.scrollTo = scrollTo
      el.scrollBy = scrollBy
      el.removeEventListener('scroll', scrolled)
    },
  }
}
