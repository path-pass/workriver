// An agent as a small coloured mark, the same on both pages (page.md 21.4: kept as is; the
// old page's button that opens a terminal view is in Terminal.tsx).
import { createContext, useContext } from 'react'
import { pieces, visible } from '@/content/visible'
import { useT } from '@/i18n'
import { Tip } from '@/ui/Tip'

// Names one letter apart land far apart on the colour wheel.
const hue = (name: string) => [...name].reduce((n, ch) => (n * 31 + ch.charCodeAt(0) * 97) % 360, 7)

/** What each live agent's session is about, by name, for the marks' tooltips. */
export const Topics = createContext<Map<string, string>>(new Map())

/**
 * Two letters for a name; a numbered one ("claude 2") keeps its number: "C2". A letter is one
 * of visible()'s pieces, so a mark (`⟨U+202E⟩`) is a letter whole, never its bracket alone.
 */
export function initials(name: string) {
  const words = name.split(/[-_\s]+/).filter(Boolean).map(pieces)
  const last = words.at(-1) ?? []
  if (words.length > 1 && /^\d+$/.test(last.join(''))) return [words[0][0], ...last].slice(0, 3).join('').toUpperCase()
  return words.map(w => w[0]).slice(0, 2).join('').toUpperCase()
}

/** An agent as a small coloured mark, the same wherever it shows up. */
export function Who({ name, live = false, topic: given }: { name: string; live?: boolean; topic?: string }) {
  const { t } = useT()
  const topics = useContext(Topics)
  const topic = given ?? topics.get(name)
  const label = topic ? `${name} · ${topic}` : name
  return (
    <Tip text={live ? t('who.writing', { name: label }) : label}>
      <span className="who" data-live={live || undefined} style={{ background: `hsl(${hue(name)} 55% 40%)` }}>
        {initials(visible(name))}
      </span>
    </Tip>
  )
}
