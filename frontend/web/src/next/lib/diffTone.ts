// How a diff's line is drawn wherever a diff is (an output's row, the code view): its tint by
// the kind of line, and its mark's colour, so a diff looks the same in both places.

/** A line's background: added and removed lines green and red (presentation.md), context plain. */
export const TINT = { insert: 'bg-[var(--add-row)]', delete: 'bg-[var(--del-row)]', context: '' } as const
/** A line's mark. */
export const MARK = { insert: '+', delete: '-', context: ' ' } as const
/** The colour of a line's mark. */
export const MARK_TONE = { insert: 'text-[color:var(--add)]', delete: 'text-[color:var(--del)]', context: 'text-ink-2' } as const
/** A changed word's background in a paired line: the tone diff2html marks words with (index.css). */
export const WORD_TONE = { insert: 'bg-[var(--add-gut)]', delete: 'bg-[var(--del-gut)]' } as const
