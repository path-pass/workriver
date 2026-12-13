// The frames of page.md section 11: what a view shows while it loads, when its read failed,
// when what it names is not here, and where a part is built by a later slice.
import { visible } from '@/content/visible'
import { CopyButton } from '@/ui/CopyButton'
import { Button } from '@/ui/primitives/button'
import { cn } from '@/lib/utils'
import { Broken, Refused, SessionMoved, SignedOut, Unreachable } from '../api/client'
import { apiText, useApiText } from '../api/text'
import { hasText } from '@/i18n/next'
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

/** Whether a failure is "not here": the thing is missing, or the reader may not read it. */
export function isNotHere(e: unknown): boolean {
  return e instanceof Refused && (e.status === 404 || e.status === 403)
}

/** The words of a refusal: the dictionaries' text for its code, else the service's sentence; drawn visible. */
export function useRefusalWords() {
  const { t } = useApiText()
  const words = (e: unknown): string => {
    if (e instanceof Unreachable) return t('unreachable')
    if (e instanceof Broken) return t('broken', { field: e.field })
    if (e instanceof SignedOut) return t('signedOut')
    if (e instanceof SessionMoved) return t('sessionMoved')
    if (e instanceof Refused) {
      const key = `codes.${e.refusal.code.replace(/\./g, '_')}`
      return hasText('api', key) ? apiText(key as never, e.refusal.params as Record<string, string>) : e.refusal.message
    }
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

/** A failed read, in its place: "could not read: <words>" and "try again"; never an empty list. */
export function FailedRead({ error, retry, dark = false }: { error: unknown; retry: () => void; dark?: boolean }) {
  const words = useRefusalWords()
  const { t } = useAppText()
  return (
    <div role="alert" className={cn('flex flex-col items-start gap-2 px-4 py-3 text-xs', dark ? 'text-rail-ink' : 'text-ink')} data-failed="">
      <span>{t('couldNotRead', { words: words(error) })}</span>
      <Button size="xs" variant="outline" onClick={retry}>{t('tryAgain')}</Button>
    </div>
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
