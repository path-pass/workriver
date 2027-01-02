// What a press does (page.md 10): the act done is the one the user saw when the press began,
// whatever the page read meanwhile. A press is the primary button going down on the act, or
// Space or Enter on it, while the act is open; it records its target. Each pointer and each key
// has a press of its own, from its start to its click: only the click that ends that press does
// the act, once, on that target. Whatever else ends it (a release elsewhere, a cancel, a context
// menu, the window losing the focus, or the button, but for a pointer's press when the focus goes
// to nothing or to what holds the button) forgets it, and a pointer's click with no press on
// record does nothing. An activation that is no pointer's and no key's (a screen reader, a voice
// command) takes what is shown at that moment, if the act is open then.
//
// Our own and not React Aria's `usePress` (react-aria 3.54.0, read and run on 2026-12-25), which
// does not hold these rules: its click ends the press there is, whichever pointer the click
// names; it clicks by itself 80 ms after a release no click followed; a context menu or the
// window losing the focus leaves its press; a button disabled meanwhile cancels it, where a press
// that was valid when it began ends here; slid off and back it begins anew, on a new target. Ours
// would stand on top of it, for 7.1 KB more (minified, gzip) where this file is about 1 KB. Radix
// has no press of its own. From it is how a click that is no pointer's is told (`isVirtualClick`).
// https://github.com/adobe/react-spectrum/blob/5b5b089cd856dbf76a2b893fb75a588fb381838c/packages/react-aria/src/interactions/usePress.ts
import { useEffect, useReducer, useRef, type FocusEvent, type KeyboardEvent, type MouseEvent, type PointerEvent } from 'react'

interface Press<T> {
  target: T
  /** Its click comes next: its pointer was let go on the button, or its key clicks now. */
  ending: boolean
}

/** A pointer by its id, a key by its name. */
type By = number | string
const isKey = (by: By) => typeof by === 'string'

/** How long a released press waits for its click: well over what a browser takes, a phone's too. */
const CLICK_WITHIN_MS = 1000

/**
 * The handlers of a button whose act is about `shown`. `open`: the act applies and may be done
 * now; a press that begins while it is not starts nothing. While a press of it is `held`, or it is
 * `focused`, it stays though it is no longer offered; `byKey`: the focus is one the browser shows.
 */
export function usePress<T>(shown: T, open: boolean, act: (target: T) => void) {
  const [, redraw] = useReducer((n: number) => n + 1, 0)
  const at = useRef<{ presses: Map<By, Press<T>>; focused: boolean; byKey: boolean; watch: AbortController | null }>({ presses: new Map(), focused: false, byKey: false, watch: null }).current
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
      if (e.target instanceof Node && button.contains(e.target)) {
        // On the button itself: its click follows, or none does, as the browser judges.
        press.ending = true
        setTimeout(() => forget((_, p) => p === press), CLICK_WITHIN_MS)
      } else forget(by => by === e.pointerId)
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

  /**
   * What a click is (Pointer Events 4.2.12.1): of no pointer when it says so (id -1, or no type
   * and no press on record for its id) or, being an old MouseEvent, counts nothing. The press it
   * ends: for a pointer it names that pointer's and no other; else the one whose click was to
   * come, if there is just one.
   */
  const read = (e: MouseEvent<HTMLElement>): { virtual: boolean; press: [By, Press<T>] | undefined } => {
    const { pointerId: id, pointerType: type } = e.nativeEvent as Partial<globalThis.PointerEvent>
    const virtual = id === undefined ? e.detail === 0 : id === -1 || (!type && !at.presses.has(id))
    const coming = [...at.presses].filter(([by, p]) => p.ending && isKey(by) === virtual)
    return { virtual, press: virtual || id === undefined ? (coming.length === 1 ? coming[0] : undefined) : coming.find(([by]) => by === id) }
  }

  return {
    held: at.presses.size > 0,
    focused: at.focused,
    byKey: at.focused && at.byKey,
    handlers: {
      onPointerDown: (e: PointerEvent<HTMLElement>) => {
        if (e.button !== 0) return
        // A finger's release is then given to what is under it, as the mouse's is.
        if (e.currentTarget.hasPointerCapture?.(e.pointerId)) e.currentTarget.releasePointerCapture(e.pointerId)
        if (open) begin(e.pointerId, e.currentTarget)
      },
      onKeyDown: (e: KeyboardEvent<HTMLElement>) => {
        at.byKey = true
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
      onFocus: (e: FocusEvent<HTMLElement>) => {
        at.focused = true
        at.byKey = e.currentTarget.matches(':focus-visible')
        redraw()
      },
      onBlur: (e: FocusEvent<HTMLElement>) => {
        at.focused = false
        // To nothing, or to what holds it: WebKit takes the focus off a button the mouse presses.
        forget(by => isKey(by) || (e.relatedTarget !== null && !e.relatedTarget.contains(e.currentTarget)))
      },
      onClick: (e: MouseEvent<HTMLElement>) => {
        const { virtual, press } = read(e)
        if (press) {
          forget((_, p) => p === press[1])
          act(press[1].target)
        } else if (virtual && open) act(shown)
      },
    },
  }
}
