// What the user was writing when its task or intent ended elsewhere (page.md 10): the field stays
// where it is, read-only; in the room of the controls that sent it stand why it cannot be sent and
// what can still be done with it. Nothing of its row changes its place.
import type { ReactNode } from 'react'
import { cn } from '@/lib/utils'
import { Button } from '@/ui/primitives/button'
import { CopyButton } from '@/ui/CopyButton'
import { useIntentText } from '../text'
import type { Late } from './types'

/** Controls, and once they are over `instead` in exactly their room, at once: a control that faded would lie under it. */
export function Room({ instead, className, children }: { instead?: ReactNode; className?: string; children: ReactNode }) {
  return (
    <div className={cn('relative flex min-h-6 flex-wrap items-center gap-2', className)}>
      <div className={cn('contents', instead && 'invisible **:transition-none')}>{children}</div>
      {instead && <div className="absolute inset-0 flex items-center gap-2">{instead}</div>}
    </div>
  )
}

/** Why it cannot be sent: cut where it is narrow, whole on hover. */
export function Why({ late }: { late: Late }) {
  const { t } = useIntentText()
  const why = t('task.cannotSend', { why: t(`task.late.${late}`) })
  return <span className="min-w-0 flex-1 truncate text-xs text-ink-2" title={why} role="status" data-late={late}>{why}</span>
}

/** What is left to do with a text that cannot be sent. */
export function Left({ text, discard }: { text: string; discard: () => void }) {
  const { t } = useIntentText()
  return (
    <span className="ml-auto flex flex-none items-center gap-2">
      {text && <CopyButton text={text} label={t('task.copyText')} />}
      <Button type="button" variant="ghost" size="xs" className="rounded-sm" onClick={discard}>{t('task.discard')}</Button>
    </span>
  )
}
