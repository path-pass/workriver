// What another wrote, as the page draws it (page.md 5.3, security.md "Shown as text"): a
// control character (an escape of a terminal, any C0 but tab and newline, and DEL) as its
// visible symbol, and an invisible or reordering character (a direction control, a zero-width
// joiner or space, a byte order mark: Unicode's Default_Ignorable_Code_Point, security.md "Shown
// as text") or a line or paragraph separator (U+2028, U+2029: WebKit starts a line at one) as its
// code point (`⟨U+202E⟩`), so nothing of it acts, reorders what is read, or
// makes two different texts look the same. The output's plain text and the one Markdown renderer
// (Markdown.tsx, on the text its parse decoded) draw through it. A command, a path, a change of the
// rules and an instruction the manager suggests also have a space that could pass for the plain one
// as its code point (visibleStrict).

/**
 * What is shown, but a well-formed emoji sequence first, matched whole (the group) so the
 * ignorables that build it stay as written: the three recognised subdivision flags (England,
 * Scotland, Wales: a black flag with the tags gbeng, gbsct, gbwls; any other tag string is
 * shown); pictographs (Unicode's Extended_Pictographic), each with an optional presentation
 * selector or skin tone, joined by U+200D; a keycap. The `v` flag's RGI_Emoji would name them
 * exactly but is past the build's target (ES2023), and no Unicode data table is taken for a
 * display rule: a joiner between two pictographs with no composed form stays as written.
 */
// eslint-disable-next-line no-control-regex
const SHOWN = /(\u{1F3F4}\u{E0067}\u{E0062}(?:\u{E0065}\u{E006E}\u{E0067}|\u{E0073}\u{E0063}\u{E0074}|\u{E0077}\u{E006C}\u{E0073})\u{E007F}|\p{Extended_Pictographic}(?:\uFE0F|\p{Emoji_Modifier})?(?:\u200D\p{Extended_Pictographic}(?:\uFE0F|\p{Emoji_Modifier})?)*|[0-9#*]\uFE0F?\u20E3)|[\u0000-\u0008\u000b-\u001f\u007f\u2028\u2029\p{Default_Ignorable_Code_Point}]/gu

/**
 * `s` with each control character but tab and newline as its symbol (U+2400 to U+241F, U+2421),
 * and each invisible or reordering character (Unicode's Default_Ignorable_Code_Point, which
 * holds every Bidi_Control) or line or paragraph separator as its code point, but inside a
 * well-formed emoji sequence.
 */
export function visible(s: string): string {
  return s.replace(SHOWN, (c: string, emoji: string | undefined) => (emoji !== undefined ? c : symbol(c)))
}

// eslint-disable-next-line no-control-regex
const EVERY = /(?![ \u3000])[\u0000-\u0008\u000b-\u001f\u007f\u2028\u2029\p{Default_Ignorable_Code_Point}\p{Zs}\u2800\ufff9-\ufffc]/gu

/**
 * `s` as visible() draws it, but with no emoji exception: every joiner, presentation selector
 * and tag is shown, inside a pictograph's sequence too. So are, as their code point, the spaces
 * that are not the plain one (Unicode's Zs: a no-break space makes one argument of two), but for
 * U+3000, which is seen as wide and is ordinary in Chinese and Japanese; U+2800, the blank braille
 * pattern, drawn as a gap; and U+FFF9 to U+FFFC, an annotation's marks and the object replacement
 * character. For a command, a folder, a path, a change of a project's rules and a suggested
 * instruction, where `©‍®` and `©®` must not read the same (the approval card's command and folder,
 * the code view's paths, a process's command line).
 */
export function visibleStrict(s: string): string {
  return s.replace(EVERY, symbol)
}

/** `s` as visibleStrict() draws it, where it is of one line: a tab and a line end are marked too. */
export const visibleLine = (s: string) => visibleStrict(s).replace(/[\t\n]/g, symbol)

/** What visible() draws, in the pieces a shortening keeps or leaves out whole: a `⟨U+…⟩` mark, any other code point. */
export function pieces(s: string): string[] {
  return s.match(/\u27e8U\+[0-9A-F]{4,6}\u27e9|[^]/gu) ?? []
}

/** The first of `ps` that together hold at most `n` code points: a mark is never cut. */
export function fit(ps: readonly string[], n: number): string[] {
  const out: string[] = []
  let used = 0
  for (const p of ps) {
    used += [...p].length
    if (used > n) break
    out.push(p)
  }
  return out
}

/** One character as it is shown: a control as its symbol, any other as its code point. */
function symbol(c: string): string {
  const n = c.codePointAt(0)!
  if (n === 0x7f) return '␡'
  if (n < 0x20) return String.fromCharCode(0x2400 + n)
  return `⟨U+${n.toString(16).toUpperCase().padStart(4, '0')}⟩`
}
