// Only for the command and paths on an approval card (page.md 8.3).
import { visibleStrict } from '@/content/visible'
import { CopyButton } from '@/ui/CopyButton'
import { useChatText } from '../text'

const outside = /[^\p{ASCII}]/u
const point = (c: string) => 'U+' + c.codePointAt(0)!.toString(16).toUpperCase().padStart(4, '0')

export function Marked({ text }: { text: string }) {
  if (!outside.test(text)) return visibleStrict(text)
  return text.split(/([^\p{ASCII}]+)/u).map((part, i) => {
    if (i % 2 === 0) return visibleStrict(part)
    // Keep neighbouring visible characters together, including combining marks.
    return part.split(/([\p{Default_Ignorable_Code_Point}\p{Cf}\p{Cc}\p{Z}])/u).map((run, j) => {
      if (!run) return null
      return j % 2 === 1
        ? <span key={j} className="bg-del-row text-destructive">[{point(run)}]</span>
        : <mark key={j} className="bg-ink/10 text-inherit" title={Array.from(run, point).join(' ')}>{run}</mark>
    })
  })
}

export function MarkNote({ texts }: { texts: string[] }) {
  const { t } = useChatText()
  return texts.some(text => outside.test(text)) ? <p className="text-xs text-ink-2">{t('ask.marked')}</p> : null
}

export function Original({ text }: { text: string }) {
  const { t } = useChatText()
  return outside.test(text) ? <CopyButton className="self-start" text={text} label={t('ask.original')} /> : null
}
