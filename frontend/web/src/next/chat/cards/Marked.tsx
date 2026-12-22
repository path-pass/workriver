// Only for commands, paths, summaries and option terms on approval cards (page.md 8.3).
import { visibleStrict } from '@/content/visible'
import { CopyButton } from '@/ui/CopyButton'
import { useChatText } from '../text'

const outside = /[^\p{ASCII}]/u
const point = (c: string) => 'U+' + c.codePointAt(0)!.toString(16).toUpperCase().padStart(4, '0')

export function Marked({ text }: { text: string }) {
  if (!outside.test(text)) return visibleStrict(text)
  return text.split(/([^\p{ASCII}]+)/u).map((part, i) => {
    if (i % 2 === 0) return visibleStrict(part)
    // A leading combining mark has no visible base inside the highlight. Label it,
    // as well as marks following a label. Isolate each run so it cannot reorder ASCII.
    return part.split(/(^\p{M}+|[\p{Default_Ignorable_Code_Point}\p{Cf}\p{Cc}\p{Z}]\p{M}*)/u).map((run, j) => {
      if (!run) return null
      return j % 2 === 1
        ? Array.from(run, (c, k) => <span key={k} className="bg-del-row text-destructive [unicode-bidi:isolate]">[{point(c)}]</span>)
        : <mark key={j} className="bg-ink/10 text-inherit [unicode-bidi:isolate]" title={Array.from(run, point).join(' ')}>{run}</mark>
    })
  })
}

export function MarkNote({ texts }: { texts: string[] }) {
  const { t } = useChatText()
  return texts.some(text => outside.test(text)) ? <p className="text-xs text-ink-2">{t('ask.marked')}</p> : null
}

export type OriginalOf = 'command' | 'tool' | 'folder' | 'permissions' | 'path' | { terms: string }

export function Original({ text, what }: { text: string; what: OriginalOf }) {
  const { t } = useChatText()
  if (!outside.test(text)) return null
  const name = typeof what === 'object'
    ? t('ask.originalOf.terms', { option: what.terms })
    : what === 'path' ? t('ask.originalOf.path', { path: visibleStrict(text) }) : t(`ask.originalOf.${what}`)
  return <CopyButton className="self-start" text={text} label={t('ask.original')} aria={name} />
}
