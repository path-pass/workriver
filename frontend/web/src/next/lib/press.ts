// What a press does (page.md 10): the act done is the one the user saw when the press began,
// whatever the page read meanwhile. A press is the primary button going down on the act, or
// Space or Enter on it; it records its target. Only the click that ends that press does the act,
// once, on that target; whatever else ends it (a release elsewhere, a cancel, a context menu,
// the window or the button losing the focus) does nothing. An activation with no press before
// it (a screen reader, a voice command) takes what is shown at that moment.
import { useEffect, useReducer, useRef, type FocusEvent, type KeyboardEvent, type MouseEvent, type PointerEvent } from 'react'

interface Press<T> {
  target: T
  /** The pointer, or the key, whose release ends it. */
  by: unknown
  /** Something else ended it: the click the browser may still send does nothing. */
  over: boolean
}

/**
 * The handlers of a button whose act is about `shown`. `kept`: a press of it is down, or it has
 * the focus, so it stays as it is though it is no longer offered.
 */
export function usePress<T>(shown: T, act: (target: T) => void) {
  const [, redraw] = useReducer((n: number) => n + 1, 0)
  // A pointer's press and a key's can overlap; the click says which of the two it ends.
  const at = useRef<{ pointer: Press<T> | null; key: Press<T> | null; focused: boolean; watch: AbortController | null }>({ pointer: null, key: null, focused: false, watch: null }).current
  useEffect(() => () => at.watch?.abort(), [at])

  const clear = (kind: 'pointer' | 'key') => {
    at[kind] = null
    if (!at.pointer && !at.key) {
      at.watch?.abort()
      at.watch = null
    }
    redraw()
  }
  const lose = (kind: 'pointer' | 'key') => {
    if (at[kind]) at[kind].over = true
    redraw()
  }

  /** While a press is down: what ends it, anywhere on the page. */
  const watch = (button: Element) => {
    if (at.watch) return
    at.watch = new AbortController()
    const on = (type: string, f: (e: Event) => void) => window.addEventListener(type, f, { capture: true, signal: at.watch!.signal })
    // A press before this one that no click ended.
    on('pointerdown', () => at.pointer && clear('pointer'))
    on('pointerup', e => {
      // On the button itself, its click follows.
      if (at.pointer?.by === (e as unknown as PointerEvent).pointerId && !(e.target instanceof Node && button.contains(e.target))) clear('pointer')
    })
    on('pointercancel', e => at.pointer?.by === (e as unknown as PointerEvent).pointerId && lose('pointer'))
    on('keyup', e => {
      const press = at.key
      // The click of a key comes with its release, in the same task: after it.
      if (press?.by === (e as unknown as KeyboardEvent).key) setTimeout(() => at.key === press && clear('key'))
    })
    on('contextmenu', () => {
      lose('pointer')
      lose('key')
    })
    on('blur', e => {
      if (e.target instanceof Node) return
      lose('pointer')
      if (at.key) clear('key')
    })
  }

  return {
    kept: at.focused || (at.pointer !== null && !at.pointer.over) || (at.key !== null && !at.key.over),
    handlers: {
      onPointerDown: (e: PointerEvent<HTMLElement>) => {
        if (e.button !== 0) return
        // A finger's release is then given to what is under it, as the mouse's is.
        if (e.currentTarget.hasPointerCapture?.(e.pointerId)) e.currentTarget.releasePointerCapture(e.pointerId)
        at.pointer = { target: shown, by: e.pointerId, over: false }
        watch(e.currentTarget)
        redraw()
      },
      onKeyDown: (e: KeyboardEvent<HTMLElement>) => {
        if (e.key !== ' ' && e.key !== 'Enter') return
        if (e.repeat) {
          // A key held down is one press: the browser would click at each repeated Enter.
          if (e.key === 'Enter') e.preventDefault()
          return
        }
        at.key = { target: shown, by: e.key, over: false }
        watch(e.currentTarget)
        redraw()
      },
      onKeyUp: (e: KeyboardEvent<HTMLElement>) => {
        // Space went down on another control, or its press is no more: the browser would still
        // click here, at a button the mouse holds.
        if (e.key === ' ' && !at.key) e.preventDefault()
      },
      onFocus: () => {
        at.focused = true
        redraw()
      },
      onBlur: (e: FocusEvent<HTMLElement>) => {
        at.focused = false
        if (at.key) clear('key')
        // To nothing: WebKit takes the focus off a button the mouse presses.
        if (e.relatedTarget) lose('pointer')
        redraw()
      },
      onClick: (e: MouseEvent<HTMLElement>) => {
        const kind = e.detail > 0 ? 'pointer' : 'key'
        const press = at[kind]
        if (press) clear(kind)
        if (press?.over) return
        act(press ? press.target : shown)
      },
    },
  }
}
