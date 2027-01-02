// The class names of the colour roles (next.css): every place that draws picked, the needs-you
// number or a state's colour takes them from here.
import type { Tone } from '../projects/words'

/** What is picked: the ink bar and a semibold title (`picked-title` on the title). */
export const PICKED = 'picked'
/** Keeps the room of the words in `data-room`, which are not drawn, under those that are: what comes, goes or is another word moves nothing. */
export const ROOM = 'grid *:col-start-1 *:row-start-1 before:invisible before:col-start-1 before:row-start-1 before:content-[attr(data-room)]'
/** A switch's picked choice: ink text; the switch draws its line in `var(--mark)`. */
export const CHOICE = 'picked-choice'
/** The needs-you number. */
export const NEED = 'need'

/** The primary action, where the user acts: violet, on the dark left column. */
export const RAIL_ACT = 'rounded-sm bg-[var(--rail-you)] px-1.5 font-[600] text-rail hover:opacity-90'

/** A state's colour, as text, on the dark left column. */
export const RAIL_TONE: Record<Tone, string> = {
  neutral: 'text-rail-ink-2',
  amber: 'text-amber',
  hold: 'text-hold',
  you: 'text-[var(--rail-you)]',
  water: 'text-water',
}

/** A state's colour, as text, on the page. */
export const TONE: Record<Tone, string> = {
  neutral: 'text-ink-2',
  amber: 'text-amber-ink',
  hold: 'text-hold-ink',
  you: 'text-you-ink',
  water: 'text-water-ink',
}
