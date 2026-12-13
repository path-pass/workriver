// The place a virtual list holds (page.md 3.3, 3.4): an agent's output, at its bottom or a
// message it was opened at. The conversation's list scrolls with shadcn's message scroller (chat/Channel.tsx).
import { useEffect, type RefObject } from 'react'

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
 * came, a row that grew, rows measured however late) the list is put there again: at its real
 * bottom (the scroller's own height, not the virtual list's estimate of it), or at its message.
 * The reader moving the view lets go, and that is read from the reader's input alone: a move of
 * the view away from its place is the reader's when it follows a turn of the wheel or a touch
 * moving on the list, or a key in the list, until that move or the list put at its place again;
 * or while a pointer is held on it (its bar). Any other move is the page's or the virtual
 * list's and lets nothing go. The view at the bottom of a list that reaches the newest takes its
 * bottom again. The virtual list's own following holds only while it sees the bottom when rows
 * come, which a row measured taller than estimated takes from it.
 */
export function usePlace(scroller: HTMLElement | null, place: RefObject<Place>) {
  useEffect(() => {
    if (!scroller) return
    let moved = false
    let held = false
    const input = () => (moved = true)
    const key = (e: KeyboardEvent) => {
      if (SCROLLING_KEYS.has(e.key)) moved = true
    }
    const down = () => (held = true)
    const up = () => (held = false)
    const scrolled = () => {
      if (scroller.scrollHeight - scroller.clientHeight - scroller.scrollTop <= 1 && place.current.reaches) place.current.at = 'bottom'
      else if (moved || held) {
        place.current.at = null
        moved = false
      }
    }
    const sized = new ResizeObserver(() => {
      if (place.current.at === null) return
      moved = false
      if (place.current.at === 'bottom') scroller.scrollTop = scroller.scrollHeight
      else place.current.toMessage?.()
    })
    // The rows' box by its border: rows not drawn yet are the virtual list's padding.
    sized.observe(scroller)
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
}
