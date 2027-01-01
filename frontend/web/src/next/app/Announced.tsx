// A list's one quiet live region (page.md 5.3, 6.2): what appears on a row by itself is said to a
// screen reader wherever the focus is.
import { createContext, useCallback, useContext, useRef, useState, type ReactNode } from 'react'

const Announce = createContext<(text: string) => void>(() => {})

/** Says `text` once, with whatever else appeared in the same drawing. */
export const useAnnounce = () => useContext(Announce)

export function Announced({ children }: { children: ReactNode }) {
  const [said, setSaid] = useState({ n: 0, texts: [] as string[] })
  const next = useRef<string[]>([])
  const announce = useCallback((text: string) => {
    if (next.current.push(text) > 1) return
    queueMicrotask(() => {
      const texts = next.current
      next.current = []
      setSaid(s => ({ n: s.n + 1, texts }))
    })
  }, [])
  return (
    <Announce value={announce}>
      {children}
      <div role="status" className="sr-only" data-announce="">
        {/* A new element each time: the same words again are said again. */}
        <span key={said.n}>{said.texts.join('. ')}</span>
      </div>
    </Announce>
  )
}
