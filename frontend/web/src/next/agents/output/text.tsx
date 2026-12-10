// The harness's text on the page (page.md 5.3; the task: "rendered as text only, never as
// markup"): every text of a row is a text node; a control character (an escape of a
// terminal, any C0 but tab and newline, and DEL) is drawn as its visible symbol, and a
// direction-format character as its code point (`⟨U+202E⟩`, as security.md shows them), so
// nothing of it acts or reorders what is read. An agent's own words are Markdown where 5.3
// says so, with HTML shown as the text it is, no image fetched (its alt text and its address
// instead), no diagram drawn, no chip. What one row costs is bounded: a text is drawn again only
// when it changed, folded by lines and characters, and one over `LARGE` is shown folded as
// plain text with its size.
import { memo, useState, type ReactNode } from 'react'
import Markdown from 'react-markdown'
import remarkGfm from 'remark-gfm'
import { contentLang } from '@/i18n'
import { useAgentsText } from '../text'

/** A text longer than this, in characters, is shown folded as plain text with its size and "show all" (page.md 5.3). */
export const LARGE = 50_000
/** A folded text shows at most this many characters (and its lines, where it is folded by lines). */
export const FOLD_CHARS = 2_000

/**
 * `s` with each control character but tab and newline as its symbol (U+2400 to U+241F, U+2421),
 * and each direction-format character (Unicode's Bidi_Control) as its code point.
 */
export function visible(s: string): string {
  // eslint-disable-next-line no-control-regex
  return s.replace(/[\u0000-\u0008\u000b-\u001f\u007f؜‎‏‪-‮⁦-⁩]/g, c => {
    const n = c.charCodeAt(0)
    if (n === 0x7f) return '␡'
    if (n < 0x20) return String.fromCharCode(0x2400 + n)
    return `⟨U+${n.toString(16).toUpperCase().padStart(4, '0')}⟩`
  })
}

/** A size in bytes, in the page's language. */
export function useBytes() {
  const { lang } = useAgentsText()
  return (n: number) => {
    const [unit, by] = n >= 1 << 20 ? (['megabyte', 1 << 20] as const) : n >= 1 << 10 ? (['kilobyte', 1 << 10] as const) : (['byte', 1] as const)
    return new Intl.NumberFormat(lang, { style: 'unit', unit, unitDisplay: 'short', maximumFractionDigits: 1 }).format(n / by)
  }
}

/**
 * A text as it is, preformatted. Folded to `lines` lines and `FOLD_CHARS` characters with "show
 * all" when it is longer; one over `LARGE` is folded whatever `lines` says, and says its size.
 */
export const Plain = memo(function Plain({ text, lines }: { text: string; lines?: number }) {
  const { t } = useAgentsText()
  const bytes = useBytes()
  const [all, setAll] = useState(false)
  const large = text.length > LARGE
  const cut = !all && (lines !== undefined || large) ? cutAt(text, lines ?? Infinity, FOLD_CHARS) : null
  return (
    <div>
      <pre className="font-mono text-xs break-words whitespace-pre-wrap" lang={contentLang(cut ?? text)} data-plain="">
        {visible(cut ?? text)}
      </pre>
      {cut !== null && (
        <button type="button" className="text-xs text-ink-2 underline underline-offset-2" onClick={() => setAll(true)}>
          {large ? t('out.showAllOf', { size: bytes(new TextEncoder().encode(text).length) }) : t('out.showAll')}
        </button>
      )}
    </div>
  )
})

/** The first `lines` lines and at most `chars` characters of `s`, or null when it has no more. */
function cutAt(s: string, lines: number, chars: number): string | null {
  let end = s.length
  for (let k = 0, at = -1; k < lines; k++) {
    at = s.indexOf('\n', at + 1)
    if (at < 0 || at >= chars) break
    if (k === lines - 1) end = at
  }
  end = Math.min(end, chars)
  // A last newline alone is no more.
  return end < s.length && !(end === s.length - 1 && s[end] === '\n') ? s.slice(0, end) : null
}

/** An agent's own words as Markdown, as it wrote them (a full id stays a full id); over `LARGE`, plain and folded. */
export const Prose = memo(function Prose({ text }: { text: string }) {
  if (text.length > LARGE) return <Plain text={text} />
  return (
    <div className="md" lang={contentLang(text)} data-prose="">
      <Markdown
        remarkPlugins={[remarkGfm]}
        components={{
          // Nothing is fetched for a picture: its alt text and its address, as text.
          img: ({ src, alt }) => <span data-image="">{`![${alt ?? ''}](${typeof src === 'string' ? src : ''})`}</span>,
          // A link opens apart; one to the page itself (a footnote's) or to an address the
          // Markdown refused (`javascript:`, `data:` and the like: left empty) is its text.
          a: ({ href, children }) =>
            !href || href.startsWith('#') ? (
              <span data-link-off="">{children}</span>
            ) : (
              <a href={href} target="_blank" rel="noopener noreferrer">
                {children}
              </a>
            ),
          // A code block is code: no diagram is drawn of it.
          pre: ({ children }) => <pre>{children}</pre>,
        }}
      >
        {visible(text)}
      </Markdown>
    </div>
  )
})

/** A folded part: its label, and what it holds once opened. */
export function Folded({ label, children }: { label: ReactNode; children: ReactNode }) {
  const [open, setOpen] = useState(false)
  return (
    <div>
      <button type="button" className="text-xs text-ink-2 underline decoration-dotted underline-offset-2" aria-expanded={open} onClick={() => setOpen(o => !o)}>
        {label}
      </button>
      {open && <div className="mt-1">{children}</div>}
    </div>
  )
}
