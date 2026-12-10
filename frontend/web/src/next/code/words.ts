// The words that differ between a removed line and the added line it pairs with (page.md 5.2):
// jsdiff's `diffWordsWithSpace` on the two lines. Bounded by sizes alone, never by a clock: a
// line over 500 characters, or two lines more than 100 edits apart, get no marks. Two lines
// with no word in common get none either (every word would be marked: the line's tint says it).
import type { diffWordsWithSpace } from 'diff'

/** jsdiff's word diff, loaded with the reading's first page (reading.ts). */
export type Words = typeof diffWordsWithSpace

export const MOST_CHARS = 500
export const MOST_EDITS = 100

export interface Part {
  text: string
  marked: boolean
}

/** `text`, a removed (`delete`) or added (`insert`) line, as parts with the words `pair` lacks marked; null when there are no marks. */
export function marks(words: Words, type: 'insert' | 'delete', text: string, pair: string): Part[] | null {
  if (text.length > MOST_CHARS || pair.length > MOST_CHARS) return null
  const [from, to] = type === 'delete' ? [text, pair] : [pair, text]
  const changes = words(from, to, { maxEditLength: MOST_EDITS })
  if (!changes) return null
  const parts = changes.filter(c => (type === 'delete' ? !c.added : !c.removed)).map(c => ({ text: c.value, marked: type === 'delete' ? c.removed : c.added }))
  return parts.some(p => !p.marked && p.text.trim() !== '') && parts.some(p => p.marked) ? parts : null
}
