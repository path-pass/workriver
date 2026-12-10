// What another wrote, as the page draws it (page.md 5.3, security.md "Shown as text"): a
// control character (an escape of a terminal, any C0 but tab and newline, and DEL) as its
// visible symbol, and an invisible or reordering character (a direction control, a zero-width
// joiner or space, a byte order mark: Unicode's Default_Ignorable_Code_Point, security.md "Shown
// as text") as its code point (`⟨U+202E⟩`), so nothing of it acts, reorders what is read, or
// makes two different texts look the same. The output's plain text and the one Markdown renderer
// (Markdown.tsx, on the text its parse decoded) draw through it.

/**
 * `s` with each control character but tab and newline as its symbol (U+2400 to U+241F, U+2421),
 * and each invisible or reordering character (Unicode's Default_Ignorable_Code_Point, which
 * holds every Bidi_Control) as its code point.
 */
export function visible(s: string): string {
  // eslint-disable-next-line no-control-regex
  return s.replace(/[\u0000-\u0008\u000b-\u001f\u007f\p{Default_Ignorable_Code_Point}]/gu, c => {
    const n = c.codePointAt(0)!
    if (n === 0x7f) return '␡'
    if (n < 0x20) return String.fromCharCode(0x2400 + n)
    return `⟨U+${n.toString(16).toUpperCase().padStart(4, '0')}⟩`
  })
}
