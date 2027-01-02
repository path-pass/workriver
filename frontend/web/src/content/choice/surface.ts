// A question's options in the form the component reads (docs/design/ui/content.md, Options): a
// fixed subset of A2UI v1.0 (a `createSurface` message whose second component is a
// single-choice ChoicePicker), and the values whose answer needs a note. The page makes it of
// the gate's options (next/intents/detail/shapes.ts), reads them out of it, and ends them with
// its own "None of these" and "Problem". Anything that is not the subset's shape reads as no
// options at all: nothing of it is drawn.

/** The form: the A2UI surface, and the values that need the user's note. */
export interface Choice {
  surface: { version?: string; createSurface?: { components?: unknown[] } & Record<string, unknown> } & Record<string, unknown>
  needs_note?: string[]
}

/** One option: the value stored and sent back, the words shown (the asker's, plain text). */
export interface ChoiceOption {
  value: string
  label: string
}

/** The options, in the order shown; none when the surface is not the subset's. */
export function optionsOf(c: Choice): ChoiceOption[] {
  if (c.surface.version !== '1.0') return []
  const picker = c.surface.createSurface?.components?.[1] as { component?: unknown; options?: unknown } | undefined
  if (picker?.component !== 'ChoicePicker' || !Array.isArray(picker.options)) return []
  const options = picker.options as { label?: unknown; value?: unknown }[]
  return options.every(o => typeof o.label === 'string' && typeof o.value === 'string')
    ? options.map(o => ({ value: o.value as string, label: o.label as string }))
    : []
}

/** The words of the option with this value. */
export const labelOf = (c: Choice, value: string) => optionsOf(c).find(o => o.value === value)?.label

/**
 * The answer outside the options, "None of these", which workriver adds to every choice (the
 * service's `OTHER`; the surface does not hold it). Picked with a note, the user's instruction in place
 * of an option.
 */
export const OTHER = 'other'

/** Whether this value is workriver's Other (an asker's option of that value, recorded before the rule, stays theirs). */
export const isOther = (c: Choice, value: string) => value === OTHER && labelOf(c, value) === undefined

/** "Problem" in a gate's list: a result, not an option, so a value that no option's id can be (`[a-z0-9-]`). */
export const PROBLEM = '#problem'

/** Whether picking this value needs a note: an option the asker marked, and the page's own two. */
export const needsNote = (c: Choice, value: string) => (c.needs_note ?? []).includes(value) || isOther(c, value) || value === PROBLEM

/**
 * Whether a note shows nothing, as the service counts it (`shows_nothing`):
 * only spaces, control characters and marks that hide or reorder text (a pasted zero-width
 * space reaches the agent as nothing). Such a note is no note.
 */
export const showsNothing = (note: string) => /^[\s\p{Cc}\u200b-\u200f\u202a-\u202e\u2066-\u2069\ufeff]*$/u.test(note)

/** The note's words for the value picked, when it needs one: what it is for, and the line that misses it. */
export function noteWords(choice: Choice, picked: string | undefined) {
  if (picked === undefined || !needsNote(choice, picked)) return undefined
  if (picked === PROBLEM) return { prompt: 'choice.problemNote', missing: 'choice.problemNeedNote' } as const
  return isOther(choice, picked) ? { prompt: 'choice.otherNote', missing: 'choice.otherNeedNote' } as const : { prompt: 'choice.noteNeeded', missing: 'choice.needNote' } as const
}
