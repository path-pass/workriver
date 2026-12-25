// What a press does (page.md 10): the act done is the one the user saw when the press began,
// whatever the page read meanwhile. A press is the primary button going down on the act, or
// Space or Enter on it, while the act is open; it records its target. Each pointer and each key
// has a press of its own, from its start to its click: only the click that ends that press does
// the act, once, on that target. Whatever else ends it (a release elsewhere, a cancel, a context
// menu, the window or the button losing the focus) forgets it, and a pointer's click with no
// press on record does nothing. An activation that is no pointer's and no key's (a screen
// reader, a voice command) takes what is shown at that moment, if the act is open then.
import { useEffect, useReducer, useRef, type FocusEvent, type KeyboardEvent, type MouseEvent, type PointerEvent } from 'react'

interface Press<T> {
  target: T
  /** Its click comes next: its pointer was let go on the button, or its key clicks now. */
  ending: boolean
}

/** A pointer by its id, a key by its name. */
type By = number | string
const isKey = (by: By) => typeof by === 'string'

/**
 * The handlers of a button whose act is about `shown`. `open`: the act applies and may be done
 * now; a press that begins while it is not starts nothing. `kept`: a press of it is down, or it
 * has the focus, so it stays as it is though it is no longer offered.
 */
export function usePress<T>(shown: T, open: boolean, act: (target: T) => void) {
  const [, redraw] = useReducer((n: number) => n + 1, 0)
  const at = useRef<{ presses: Map<By, Press<T>>; focused: boolean; watch: AbortController | null }>({ presses: new Map(), focused: false, watch: null }).current
  useEffect(() => () => at.watch?.abort(), [at])

  /** Forgets the presses that `which` names. */
  const forget = (which: (by: By, press: Press<T>) => boolean) => {
    for (const [by, press] of [...at.presses]) if (which(by, press)) at.presses.delete(by)
    if (at.presses.size === 0) {
      at.watch?.abort()
      at.watch = null
    }
    redraw()
  }
  const begin = (by: By, button: Element, ending = false) => {
    at.presses.set(by, { target: shown, ending })
    watch(button)
    redraw()
  }

  /** While a press is down: what ends it, anywhere on the page. */
  const watch = (button: Element) => {
    if (at.watch) return
    at.watch = new AbortController()
    const on = <E extends Event>(type: string, f: (e: E) => void) => window.addEventListener(type, f as (e: Event) => void, { capture: true, signal: at.watch!.signal })
    // Presses before this one that no click ended: the same pointer's, and those let go.
    on<globalThis.PointerEvent>('pointerdown', e => forget((by, p) => by === e.pointerId || (!isKey(by) && p.ending)))
    on<globalThis.PointerEvent>('pointerup', e => {
      const press = at.presses.get(e.pointerId)
      if (!press) return
      // On the button itself, its click follows.
      if (e.target instanceof Node && button.contains(e.target)) press.ending = true
      else forget(by => by === e.pointerId)
    })
    on<globalThis.PointerEvent>('pointercancel', e => forget(by => by === e.pointerId))
    on<globalThis.KeyboardEvent>('keyup', e => {
      const press = at.presses.get(e.key)
      if (!press) return
      press.ending = true
      // The click of Space comes with its release, in the same task: after it.
      setTimeout(() => forget((by, p) => by === e.key && p === press))
    })
    on('contextmenu', () => forget(() => true))
    on('blur', e => {
      if (!(e.target instanceof Node)) forget(() => true)
    })
  }

  /** The press this click ends: the one whose click was to come, if there is just one. */
  const ended = (e: MouseEvent<HTMLElement>): [By, Press<T>] | undefined => {
    const pointers = e.detail > 0
    const coming = [...at.presses].filter(([by, p]) => p.ending && isKey(by) !== pointers)
    // Chromium's click names its pointer; WebKit's does not.
    const id = (e.nativeEvent as Partial<globalThis.PointerEvent>).pointerId
    return coming.find(([by]) => by === id) ?? (coming.length === 1 ? coming[0] : undefined)
  }

  return {
    kept: at.focused || at.presses.size > 0,
    handlers: {
      onPointerDown: (e: PointerEvent<HTMLElement>) => {
        if (e.button !== 0) return
        // A finger's release is then given to what is under it, as the mouse's is.
        if (e.currentTarget.hasPointerCapture?.(e.pointerId)) e.currentTarget.releasePointerCapture(e.pointerId)
        if (open) begin(e.pointerId, e.currentTarget)
      },
      onKeyDown: (e: KeyboardEvent<HTMLElement>) => {
        if (e.key !== ' ' && e.key !== 'Enter') return
        // Enter clicks as it goes down, and again at each repeat: held down it is one press.
        if (e.key === 'Enter' && (e.repeat || !open)) e.preventDefault()
        else if (!e.repeat && open) begin(e.key, e.currentTarget, e.key === 'Enter')
      },
      onKeyUp: (e: KeyboardEvent<HTMLElement>) => {
        // Space went down on another control, or began nothing here, or its press is no more:
        // the browser would still click.
        if (e.key === ' ' && !at.presses.has(' ')) e.preventDefault()
      },
      onFocus: () => {
        at.focused = true
        redraw()
      },
      onBlur: (e: FocusEvent<HTMLElement>) => {
        at.focused = false
        // To nothing: WebKit takes the focus off a button the mouse presses.
        forget(by => isKey(by) || e.relatedTarget !== null)
      },
      onClick: (e: MouseEvent<HTMLElement>) => {
        const press = ended(e)
        if (press) {
          forget(by => by === press[0])
          act(press[1].target)
        } else if (e.detail === 0 && open) act(shown)
      },
    },
  }
}
