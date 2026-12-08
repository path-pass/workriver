// A manager's line where it is referred to (page.md 3.2, 4): the crown, its state in 5.3's
// words, and "start again" (W6) where its state calls for it: the one action a reference may
// carry. Its refusal shows in place.
import { Crown } from 'lucide-react'
import { cn } from '@/lib/utils'
import { useAct } from '../api/act'
import * as calls from '../api/calls'
import type { Agent } from '../api/types'
import { RefusalLine } from '../app/frames'
import { RAIL_ACT, RAIL_TONE } from '../app/roles'
import { useProjectsText } from './text'
import { agentFact, agentLine, managerStartable } from './words'

/** A time on a line: the hour today, else the day. */
export function shortTime(ms: number, lang: string, now = Date.now()): string {
  const d = new Date(ms)
  const today = new Date(now).toDateString() === d.toDateString()
  return new Intl.DateTimeFormat(lang, today ? { timeStyle: 'short' } : { dateStyle: 'medium' }).format(d)
}

export function ManagerLine({ project, manager }: { project: string; manager: Agent | null | undefined }) {
  const { t, lang } = useProjectsText()
  const w = useAct()
  if (manager === undefined) return null
  const said = agentLine(manager)
  const fact = agentFact(manager)
  const timed = (v: Record<string, string | number> | undefined) => {
    const out = { ...v }
    if (typeof out.since === 'number') out.since = shortTime(out.since, lang)
    return out
  }
  const values = timed(said.values)
  return (
    <div className="flex flex-col gap-1" data-manager-line="">
      <div className="flex min-w-0 items-center gap-1.5 text-xs">
        <Crown aria-label={t('manager')} size={12} strokeWidth={1.6} className="flex-none text-rail-ink-2" />
        {manager && <span className="flex-none text-rail-ink-2">{manager.name}</span>}
        <span className={cn('min-w-0 truncate', RAIL_TONE[said.tone])}>{t(said.key as never, values)}</span>
        {fact && <span className={cn('min-w-0 truncate', RAIL_TONE[fact.tone])}>{t('agent.beside', { fact: t(fact.key as never, timed(fact.values)) })}</span>}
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
