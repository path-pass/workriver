// The harness's text on the page (page.md 5.3; the task: "rendered as text only, never as
// markup"): every text of a row is a text node, with its controls visible (content/visible.ts),
// so nothing of it acts or reorders what is read. An agent's own words are Markdown where 5.3
// says so, drawn by the page's one renderer (content/Markdown.tsx, its rules for links, images
// and the decoded text) as written: HTML shown as the text it is, no diagram drawn, no chip.
// What one row costs is bounded: a text is drawn again only when it changed, folded by lines
// and characters, and one over `LARGE` is shown folded as plain text with its size.
import { createContext, lazy, memo, Suspense, useContext, useState, type ReactNode } from 'react'
import { contentLang } from '@/i18n'
import { visible } from '@/content/visible'
import { Opened, useOpenedIn } from '../../chat/opened'
import { useAgentsText } from '../text'

const MarkdownView = lazy(() => import('@/content/Markdown'))

/** A text longer than this, in characters, is shown folded as plain text with its size and "show all" (page.md 5.3). */
export const LARGE = 50_000
/** A folded text shows at most this many characters (and its lines, where it is folded by lines). */
export const FOLD_CHARS = 2_000

export const FoldRow = createContext<{ opened: Opened; id: string } | null>(null)

/** Outside the output list (e.g. an approval's diff), each part keeps its own choice. */
function useFold(part: string) {
  const row = useContext(FoldRow)
  const [opened] = useState(() => row?.opened ?? new Opened())
  return useOpenedIn(opened, row?.id ?? '', part, false)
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
export const Plain = memo(function Plain({ text, lines, part = 'text' }: { text: string; lines?: number; part?: string }) {
  const { t } = useAgentsText()
  const bytes = useBytes()
  const [all, setAll] = useFold(part)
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
    <div data-prose="">
      <Suspense fallback={<p className="whitespace-pre-wrap">{visible(text)}</p>}>
        <MarkdownView text={text} asWritten webLinks />
      </Suspense>
    </div>
  )
})

/** A folded part: its label, and what it holds once opened. */
export function Folded({ label, children }: { label: ReactNode; children: ReactNode }) {
  const [open, setOpen] = useFold('fold')
  return (
    <div>
      <button type="button" className="text-xs text-ink-2 underline decoration-dotted underline-offset-2" aria-expanded={open} onClick={() => setOpen(!open)}>
        {label}
      </button>
      {open && <div className="mt-1">{children}</div>}
    </div>
  )
}
