// Why files or a text cannot be sent as they are (page.md 14.2), under a box or a form.
import { visible } from '@/content/visible'
import type { Over } from './compose'
import { useChatText } from './text'

export function TooMuch({ over }: { over: Over }) {
  const { t } = useChatText()
  return (
    <p role="alert" className="mt-1 text-xs text-del" data-problem={over.kind}>
      {over.kind === 'tooMany' ? t('compose.tooMany', { most: over.most }) : over.kind === 'longName' ? t('compose.longName', { name: visible(over.name), most: over.most }) : t('compose.tooLarge', { most: over.most / 1024 / 1024 })}
    </p>
  )
}
