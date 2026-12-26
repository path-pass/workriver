// Esc, one thing a press (page.md 13): what is open over the page's work, by what is on top of
// what. One listener for all of them, so that one press never closes two.
import { useEffect, useRef } from 'react'
import { isField } from '@/lib/isField'

const ORDER = ['thread', 'panel', 'line'] as const
type Layer = (typeof ORDER)[number]

const open = new Map<Layer, () => void>()

function onKey(e: KeyboardEvent) {
  if (e.key !== 'Escape' || e.defaultPrevented || isField(e.target) || document.querySelector('[role="dialog"]')) return
  const top = ORDER.find(l => open.has(l))
  if (top !== undefined) open.get(top)!()
}

/** While shown (and `on`), Esc does `close`, when nothing above `layer` is open. */
export function useEscape(layer: Layer, close: () => void, on = true) {
  const latest = useRef(close)
  latest.current = close
  useEffect(() => {
    if (!on) return
    const act = () => latest.current()
    if (open.size === 0) window.addEventListener('keydown', onKey)
    open.set(layer, act)
    return () => {
      // Another of the same layer may have taken its place in this commit.
      if (open.get(layer) === act) open.delete(layer)
      if (open.size === 0) window.removeEventListener('keydown', onKey)
    }
  }, [layer, on])
}
