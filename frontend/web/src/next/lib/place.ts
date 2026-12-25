// The end of an agent's output (page.md 5). The conversation has its own scroller.
import { useCallback, useEffect, useRef, type RefObject } from 'react'
import { flushSync } from 'react-dom'

/** The keys that scroll a list that has the focus. */
const SCROLLING_KEYS = new Set(['ArrowUp', 'ArrowDown', 'PageUp', 'PageDown', 'Home', 'End', ' '])

export interface Place {
  at: 'bottom' | null
}

/**
 * On resize or scroll, follow only as far as Virtuoso has measured. Scrolling farther
 * can take a taller row out of the window before Virtuoso can measure it.
 * An upward wheel turn or key, a touch or a scrollbar drag lets go only if the view
 * moves away. Keep the top at input until a scroll event shows the move or the scroll
 * from our own write shows the input moved nothing. Returning to the end holds it again.
 *
 * Known limit: if a prepend exactly cancels the reader's move and the height report
 * arrives before the scroll event, the top looks unchanged. That one move is lost.
 */
export function usePlace(scroller: HTMLElement | null, place: RefObject<Place>) {
  const height = useRef(0)
  const resized = useRef<(() => void) | null>(null)
  useEffect(() => {
    if (!scroller) return
    let moved: number | null = null
    let wrote: number | null = null
    // The place of our last write until the browser's event of it: unlike `wrote`, kept at input.
    let echo: number | null = null
    let pointerTop: number | null = null
    let touchTop: number | null = null
    // At the end, a downward wheel turn or key cannot move the reader away.
    const input = (e: Event) => {
      if (e.type === 'touchmove') touchTop ??= scroller.scrollTop
      else if (place.current.at !== 'bottom' || (scroller.scrollTop > 0 && (!(e instanceof WheelEvent) || e.deltaY < 0))) {
        moved ??= scroller.scrollTop
        // Input after our write: the next scroll event may carry its move, not only our echo.
        wrote = null
      }
    }
    const key = (e: KeyboardEvent) => {
      const up = e.key === 'ArrowUp' || e.key === 'PageUp' || e.key === 'Home' || (e.key === ' ' && e.shiftKey)
      if (up || (place.current.at !== 'bottom' && SCROLLING_KEYS.has(e.key))) input(e)
    }
    const down = () => (pointerTop = scroller.scrollTop)
    const up = () => {
      if (pointerTop !== null && scroller.scrollTop !== pointerTop) moved ??= pointerTop
      pointerTop = null
    }
    const keepPlace = (onScroll: boolean) => {
      const top = scroller.scrollTop
      const end = top + scroller.clientHeight
      const atBottom = scroller.scrollHeight - end <= 1
      if (touchTop !== null && touchTop !== top) moved ??= touchTop
      touchTop = null
      // A resize can see the reader's move before the scroll event. Conversely a prepend
      // can move the view after its last resize, with no input from the reader.
      // The list can grow again before our own scroll event arrives.
      // Our event at the input's own base says nothing of the reader: their move may still come.
      const ours = onScroll && top === echo && top === moved
      if (onScroll) {
        if (top === wrote) moved = null
        wrote = echo = null
      }
      if (onScroll && atBottom) {
        if (place.current.at !== 'bottom') moved = null
        place.current.at = 'bottom'
      } else if (!atBottom && ((moved !== null && ((onScroll && !ours) || top !== moved)) || (pointerTop !== null && top !== pointerTop))) {
        place.current.at = null
        moved = null
      } else if (!atBottom && place.current.at === 'bottom' && height.current > end) {
        scroller.scrollTop = height.current - scroller.clientHeight
        wrote = echo = scroller.scrollTop
        if (moved !== null) moved = wrote
      }
      const now = scroller.scrollTop
      if (pointerTop !== null) pointerTop = now
      if (now !== top) untold = true
      if (untold && !observing) tell()
    }
    // Virtuoso chooses its rows by the place of the last scroll event, and the browser's comes
    // later: until then it draws the rows of the old place and takes the last ones out. So it is
    // told in the step that moves the view, once the move is recorded above. That event is ours,
    // not the reader's: this hook skips it. The browser's own still comes, and is handled.
    // A count, since the list can report a new height in answer and move the view again.
    // Virtuoso's own scrollTo is no way to tell it: at a place that is no whole pixel it scrolls.
    // Not inside the observer's callback: the list is drawn right after it is told, which changes the
    // size observed again within its delivery, and the browser reports a loop as an error. There the
    // browser's event is soon enough, since it comes before the next frame's callbacks, where
    // Virtuoso measures; a report of the list's that comes sooner still tells it.
    let observing = false
    let untold = false
    let telling = 0
    const tell = () => {
      untold = false
      telling++
      try {
        // `suppressFlushSync` is a property that Virtuoso's own scroll handler reads and its types do
        // not name (read in 4.18.24): take the place now, and leave the drawing to React, which does
        // it after this call and before the browser lays out. Without it the handler calls flushSync,
        // also when the list reports a height from a layout effect, where React refuses to flush and
        // warns. If a later version drops it, the test with the real list in output.test.tsx fails.
        scroller.dispatchEvent(Object.assign(new Event('scroll'), { suppressFlushSync: true }))
      } finally {
        telling--
      }
    }
    const scrolled = () => {
      if (telling) return
      untold = false
      keepPlace(true)
    }
    // Virtuoso reports a height before the padding for it is in the page, and the move stops short.
    // So it is made again as soon as the padding is in, before the browser lays out: moved only
    // from the observer below, the view is painted once where the list has no rows yet.
    // Safe because Virtuoso measures in an animation frame. With its skipAnimationFrameInResizeObserver
    // on, its report, and this with it, would come while the browser delivers sizes: the loop above.
    let short = false
    resized.current = () => {
      keepPlace(false)
      if (short || place.current.at !== 'bottom' || height.current <= scroller.scrollTop + scroller.clientHeight) return
      short = true
      queueMicrotask(() => {
        short = false
        if (resized.current === null) return
        flushSync(() => {})
        keepPlace(false)
      })
    }
    const sized = new ResizeObserver(() => {
      observing = true
      try {
        keepPlace(false)
      } finally {
        observing = false
      }
    })
    sized.observe(scroller)
    // Virtuoso can report the height before the new padding reaches the DOM.
    const rows = scroller.querySelector('[data-testid="virtuoso-item-list"]')
    if (rows) sized.observe(rows, { box: 'border-box' })
    scroller.addEventListener('scroll', scrolled, { passive: true })
    scroller.addEventListener('wheel', input, { passive: true })
    scroller.addEventListener('touchmove', input, { passive: true })
    scroller.addEventListener('keydown', key)
    scroller.addEventListener('pointerdown', down)
    window.addEventListener('pointerup', up)
    window.addEventListener('pointercancel', up)
    return () => {
      resized.current = null
      sized.disconnect()
      scroller.removeEventListener('scroll', scrolled)
      scroller.removeEventListener('wheel', input)
      scroller.removeEventListener('touchmove', input)
      scroller.removeEventListener('keydown', key)
      scroller.removeEventListener('pointerdown', down)
      window.removeEventListener('pointerup', up)
      window.removeEventListener('pointercancel', up)
    }
  }, [scroller, place])
  return useCallback((total: number) => {
    height.current = total
    resized.current?.()
  }, [])
}
