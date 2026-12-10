// How a diff's line is drawn wherever a diff is (an output's row, the code view): its tint by
// the kind of line, and its mark's colour, so a diff looks the same in both places.

/** A line's background: added and removed lines green and red (presentation.md), context plain. */
export const TINT = { insert: 'bg-[var(--add-row)]', delete: 'bg-[var(--del-row)]', context: '' } as const
/** The colour of a line's mark (+, -, a space). */
export const MARK_TONE = { insert: 'text-[color:var(--add)]', delete: 'text-[color:var(--del)]', context: 'text-ink-2' } as const
