// A manager's line where it is referred to (page.md 3.2, 4): the crown, its state in 5.3's
// words (the line of agents/line.ts, by the row the service decided), and "start again" (W6)
// where its state calls for it: the one action a reference may carry. Its refusal shows in place.
import { Crown } from 'lucide-react'
import { cn } from '@/lib/utils'
import { useAct } from '../api/act'
import * as calls from '../api/calls'
import type { Agent } from '../api/types'
import { RefusalLine } from '../app/frames'
import { RAIL_ACT, RAIL_TONE } from '../app/roles'
import { line, unusable, type Words } from '../agents/line'
import { useAgentsText } from '../agents/text'
import { useProjectsText } from './text'
import { managerStartable } from './words'

/** A time on a line: the hour today, else the day. */
export function shortTime(ms: number, lang: string, now = Date.now()): string {
  const d = new Date(ms)
  const today = new Date(now).toDateString() === d.toDateString()
  return new Intl.DateTimeFormat(lang, today ? { timeStyle: 'short' } : { dateStyle: 'medium' }).format(d)
}

export function ManagerLine({ project, manager }: { project: string; manager: Agent | null | undefined }) {
  const { t, lang } = useProjectsText()
  const { t: say } = useAgentsText()
  const w = useAct()
  if (manager === undefined) return null
  const words = (x: Words) => say(x.key as never, x.values && { ...x.values, ...(typeof x.values.since === 'number' && { since: shortTime(x.values.since, lang) }) })
  const l = manager && line(manager, undefined, id => id.slice(0, 8))
  const fact = manager && unusable(manager)
  return (
    <div className="flex flex-col gap-1" data-manager-line="">
      <div className="flex min-w-0 items-center gap-1.5 text-xs">
        <Crown aria-label={t('manager')} size={12} strokeWidth={1.6} className="flex-none text-rail-ink-2" />
        {manager && <span className="flex-none text-rail-ink-2">{manager.name}</span>}
        {!manager ? (
          <span className="min-w-0 truncate text-rail-ink-2">{t('agent.none')}</span>
        ) : l!.says ? (
          <span className={cn('min-w-0 truncate', RAIL_TONE[l!.tone])}>{words(l!.says)}</span>
        ) : (
          // A role's row never started: no state word, its start number 0 (5.3 row 6).
          <span className="min-w-0 truncate text-rail-ink-2">{say('start', { n: manager.generation })}</span>
        )}
        {fact && <span className={cn('min-w-0 truncate', RAIL_TONE[fact.tone])}>{t('agent.beside', { fact: words(fact) })}</span>}
        {managerStartable(manager) && (
          <button
            type="button"
            disabled={w.busy}
            className={cn('ml-auto flex-none text-[11px]', RAIL_ACT)}
            onClick={e => {
              e.stopPropagation()
              void w.run(() => calls.startManagerAgain(project))
            }}
          >
            {t('w6.submit')}
          </button>
        )}
      </div>
      {w.error !== null && <RefusalLine error={w.error} dark />}
    </div>
  )
}
