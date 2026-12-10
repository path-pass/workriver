// What another wrote, as the page draws it (page.md 5.3, security.md "Shown as text"): a
// control character (an escape of a terminal, any C0 but tab and newline, and DEL) as its
// visible symbol, and a direction-format character as its code point (`⟨U+202E⟩`), so nothing
// of it acts or reorders what is read. The output's plain text and the one Markdown renderer
// (Markdown.tsx, on the text its parse decoded) draw through it.

/**
 * `s` with each control character but tab and newline as its symbol (U+2400 to U+241F, U+2421),
 * and each direction-format character (Unicode's Bidi_Control) as its code point.
 */
export function visible(s: string): string {
  // eslint-disable-next-line no-control-regex
  return s.replace(/[\u0000-\u0008\u000b-\u001f\u007f\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/g, c => {
    const n = c.charCodeAt(0)
    if (n === 0x7f) return '␡'
    if (n < 0x20) return String.fromCharCode(0x2400 + n)
    return `⟨U+${n.toString(16).toUpperCase().padStart(4, '0')}⟩`
  })
}
