// The place a virtual list holds (page.md 3.3, 3.4): an agent's output, at its bottom or a
// message it was opened at. The conversation's list scrolls with shadcn's message scroller (chat/Channel.tsx).
import { useCallback, useEffect, useRef, type RefObject } from 'react'

/** The keys that scroll a list that has the focus. */
const SCROLLING_KEYS = new Set(['ArrowUp', 'ArrowDown', 'PageUp', 'PageDown', 'Home', 'End', ' '])

export interface Place {
  /** Where the list is held now: its bottom, the message it was put at, or nowhere (the reader let go). */
  at: 'bottom' | 'message' | null
  /** Whether the list reaches the newest: only then does the view at its bottom take the bottom again. */
  reaches: boolean
  /** Puts the message held at in view again. */
  toMessage?: () => void
}

/**
 * Holds `place` on the list in `scroller`. Whenever its rows or its view change size (rows that
 * came, a row that grew, rows measured however late) the list is put there again. Virtuoso
 * reports the height as it measures. Scrolling past that height to the DOM's bottom can
 * take a taller row out of the window before Virtuoso can measure it.
 * The reader moving the view lets go, and that is read from the reader's input alone: a move of
 * the view away from its place is the reader's when it follows a turn of the wheel or a touch
 * moving on the list, or a key in the list, until that move or the list put at its place again;
 * or while a pointer is held on it (its bar). Any other move is the page's or the virtual
 * list's and lets nothing go. The view at the bottom of a list that reaches the newest takes its
 * bottom again. The virtual list's own following holds only while it sees the bottom when rows
 * come, which a row measured taller than estimated takes from it.
 */
export function usePlace(scroller: HTMLElement | null, place: RefObject<Place>) {
  const height = useRef(0)
  const resized = useRef<(() => void) | null>(null)
  useEffect(() => {
    if (!scroller) return
    let moved = false
    let pointerTop: number | null = null
    let touchTop: number | null = null
    // At the end, a downward wheel turn or key cannot move the reader away.
    const input = (e: Event) => {
      if (e.type === 'touchmove') touchTop ??= scroller.scrollTop
      else if (place.current.at !== 'bottom' || (scroller.scrollTop > 0 && (!(e instanceof WheelEvent) || e.deltaY < 0))) moved = true
    }
    const key = (e: KeyboardEvent) => {
      const up = e.key === 'ArrowUp' || e.key === 'PageUp' || e.key === 'Home' || (e.key === ' ' && e.shiftKey)
      if (up || (place.current.at !== 'bottom' && SCROLLING_KEYS.has(e.key))) input(e)
    }
    const down = () => (pointerTop = scroller.scrollTop)
    const up = () => {
      if (pointerTop !== null && scroller.scrollTop !== pointerTop) moved = true
      pointerTop = null
    }
    const keepPlace = (onScroll: boolean) => {
      const top = scroller.scrollTop
      const end = top + scroller.clientHeight
      const atBottom = scroller.scrollHeight - end <= 1
      if (touchTop !== null && touchTop !== top) moved = true
      touchTop = null
      // A resize can see the reader's move before the scroll event. Conversely a prepend
      // can move the view after its last resize, with no input from the reader.
      if (onScroll && atBottom && place.current.reaches) {
        if (place.current.at !== 'bottom') moved = false
        place.current.at = 'bottom'
      } else if (!atBottom && (moved || (pointerTop !== null && top !== pointerTop))) {
        place.current.at = null
        moved = false
      } else if (!atBottom && place.current.at === 'bottom' && height.current > end) {
        scroller.scrollTop = height.current - scroller.clientHeight
      } else if (!onScroll && place.current.at === 'message') {
        place.current.toMessage?.()
      }
      if (pointerTop !== null) pointerTop = scroller.scrollTop
    }
    const scrolled = () => keepPlace(true)
    resized.current = () => keepPlace(false)
    const sized = new ResizeObserver(resized.current)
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
