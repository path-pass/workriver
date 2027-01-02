// The frames of page.md section 11: what a view shows while it loads, when its read failed,
// when what it names is not here, and where a part is built by a later slice.
import { visible } from '@/content/visible'
import { CopyButton } from '@/ui/CopyButton'
import { Button } from '@/ui/primitives/button'
import { cn } from '@/lib/utils'
import { Broken, Refused, SessionMoved, SignedOut, Superseded, Unreachable, Unreadable } from '../api/client'
import { reasonText, useApiText } from '../api/text'
import { useAppText } from './text'

/** Loading a view: a quiet placeholder where the list will be; never a spinner over the page. */
export function Placeholder({ rows = 3, dark = false }: { rows?: number; dark?: boolean }) {
  return (
    <div aria-hidden className="flex flex-col gap-2 px-4 py-3" data-placeholder="">
      {Array.from({ length: rows }, (_, k) => (
        <div key={k} className={cn('h-3 rounded-sm', dark ? 'bg-rail-2' : 'bg-sunken')} style={{ width: `${70 - k * 12}%` }} />
      ))}
    </div>
  )
}

/** The words of a refusal: the dictionaries' text for its code, else the service's sentence; drawn visible. */
export function useRefusalWords() {
  const { t } = useApiText()
  const words = (e: unknown): string => {
    if (e instanceof Unreachable) return t('unreachable')
    if (e instanceof Unreadable) return t('unreadable', { name: e.file })
    if (e instanceof Broken) return t('broken', { field: e.field })
    if (e instanceof SignedOut) return t('signedOut')
    if (e instanceof SessionMoved) return t('sessionMoved')
    if (e instanceof Superseded) return t('superseded')
    if (e instanceof Refused) return reasonText(e.refusal)
    return t('unknown')
  }
  return (e: unknown): string => visible(words(e))
}

/** A refusal's details to copy: its kind, code and parameters, visible as they are drawn. */
export function details(e: unknown): string {
  return visible(e instanceof Refused ? JSON.stringify({ status: e.status, ...e.refusal }) : String(e))
}

/** A refusal of a write, in place: its words, and "copy details" with its code. */
export function RefusalLine({ error, dark = false }: { error: unknown; dark?: boolean }) {
  const words = useRefusalWords()
  const { t } = useAppText()
  return (
    <p role="alert" className={cn('flex items-start gap-2 text-xs', dark ? 'text-rail-ink' : 'text-ink')}>
      <span className="min-w-0 flex-1">{words(error)}</span>
      <CopyButton text={details(error)} label={t('copyDetails')} className="flex-none" />
    </p>
  )
}

/** A failed read, in its place: "could not read: <words>" and "try again", unless that has its own place; never an empty list. */
export function FailedRead({ error, retry, dark = false }: { error: unknown; retry?: () => void; dark?: boolean }) {
  const words = useRefusalWords()
  const { t } = useAppText()
  return (
    <div role="alert" className={cn('flex flex-col items-start gap-2 px-4 py-3 text-xs', dark ? 'text-rail-ink' : 'text-ink')} data-failed="">
      <span>{t('couldNotRead', { words: words(error) })}</span>
      {retry && <Button size="xs" variant="outline" onClick={retry}>{t('tryAgain')}</Button>}
    </div>
  )
}

/** A failed read where one line has its room: its words cut, whole in the hint, and "try again". */
export function FailedLine({ error, retry }: { error: unknown; retry: () => void }) {
  const words = useRefusalWords()
  const { t } = useAppText()
  const said = t('couldNotRead', { words: words(error) })
  return (
    <p role="alert" className="flex min-w-0 items-start gap-2 text-ink" data-failed="">
      <span className="min-w-0 truncate" title={said}>{said}</span>
      <button type="button" className="flex-none underline underline-offset-2" onClick={retry}>{t('tryAgain')}</button>
    </p>
  )
}

/** "Not here": an address of something missing or not the reader's; nothing of it. */
export function NotHere() {
  const { t } = useAppText()
  return <p className="px-6 py-8 text-sm text-ink-2" data-not-here="">{t('notHere')}</p>
}

/** A part a later slice builds: its place, quietly named, and nothing made up in it. */
export function Later({ what }: { what: string }) {
  const { t } = useAppText()
  return <p className="px-6 py-8 text-sm text-ink-2" data-later={what}>{t('later')}</p>
}
