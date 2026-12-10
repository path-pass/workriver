// The harness's text on the page (page.md 5.3; the task: "rendered as text only, never as
// markup"): every text of a row is a text node; a control character (an escape of a
// terminal, any C0 but tab and newline, and DEL) is drawn as its visible symbol, so nothing of
// it acts. An agent's own words are Markdown where 5.3 says so, with HTML shown as the text it
// is, no image fetched (its alt text and its address instead), no diagram drawn, no chip.
import { useState, type ReactNode } from 'react'
import Markdown from 'react-markdown'
import remarkGfm from 'remark-gfm'
import { contentLang } from '@/i18n'
import { useAgentsText } from '../text'

/** `s` with each control character but tab and newline as its symbol (U+2400 to U+241F, U+2421). */
export function visible(s: string): string {
  // eslint-disable-next-line no-control-regex
  return s.replace(/[\u0000-\u0008\u000b-\u001f\u007f]/g, c => (c === '\u007f' ? '␡' : String.fromCharCode(0x2400 + c.charCodeAt(0))))
}

/** A text as it is, preformatted, folded to `lines` lines with "show all" when it is longer. */
export function Plain({ text, lines }: { text: string; lines?: number }) {
  const { t } = useAgentsText()
  const [all, setAll] = useState(false)
  const shown = visible(text)
  const cut = lines !== undefined && !all ? cutAt(shown, lines) : null
  return (
    <div>
      <pre className="font-mono text-xs break-words whitespace-pre-wrap" lang={contentLang(text)} data-plain="">
        {cut ?? shown}
      </pre>
      {cut !== null && (
        <button type="button" className="text-xs text-ink-2 underline underline-offset-2" onClick={() => setAll(true)}>
          {t('out.showAll')}
        </button>
      )}
    </div>
  )
}

/** The first `lines` lines of `s`, or null when it has no more. */
function cutAt(s: string, lines: number): string | null {
  let at = -1
  for (let k = 0; k < lines; k++) {
    at = s.indexOf('\n', at + 1)
    if (at < 0) return null
  }
  return at < s.length - 1 ? s.slice(0, at) : null
}

/** An agent's own words as Markdown, as it wrote them (a full id stays a full id). */
export function Prose({ text }: { text: string }) {
  return (
    <div className="md" lang={contentLang(text)} data-prose="">
      <Markdown
        remarkPlugins={[remarkGfm]}
        components={{
          // Nothing is fetched for a picture: its alt text and its address, as text.
          img: ({ src, alt }) => <span data-image="">{`![${alt ?? ''}](${typeof src === 'string' ? src : ''})`}</span>,
          a: ({ href, children }) => (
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
}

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
