// A manager's line where it is referred to (page.md 3.2, 4): the crown, its state in 5.3's
// words (the line of agents/line.ts, by the row the service decided), and "start again" (W6)
// where its state calls for it: the one action a reference may carry. Its refusal shows in place,
// and so does why its machine's removal rules it out, with the way out.
import { visible } from '@/content/visible'
import { Crown } from 'lucide-react'
import { cn } from '@/lib/utils'
import { useAct } from '../api/act'
import * as calls from '../api/calls'
import type { Agent, Machine } from '../api/wire'
import { RefusalLine } from '../app/frames'
import { RAIL_ACT, RAIL_TONE } from '../app/roles'
import { cutOff, line, unusable, written, type Words } from '../agents/line'
import { useAgentsText, useCause } from '../agents/text'
import { useProjectsText } from './text'

export function ManagerLine({ project, manager, machines }: { project: string; manager: Agent; machines?: Machine[] }) {
  const { t, lang } = useProjectsText()
  const { t: say } = useAgentsText()
  const w = useAct()
  const cause = useCause()
  const words = (x: Words) => say(x.key as never, written(x.values, lang, cause))
  const l = line(manager, id => id.slice(0, 8), machines)
  const fact = unusable(manager)
  const cut = cutOff(manager, machines)
  return (
    <div className="flex flex-col gap-1" data-manager-line="">
      <div className="flex min-w-0 items-center gap-1.5 text-xs">
        <Crown aria-label={t('manager')} size={12} strokeWidth={1.6} className="flex-none text-rail-ink-2" />
        <span className="flex-none text-rail-ink-2">{visible(manager.name)}</span>
        {l.says ? (
          <span className={cn('min-w-0 truncate', RAIL_TONE[l.tone])} title={words(l.says)}>{words(l.says)}</span>
        ) : (
          // A role's row never started: no state word, its start number 0 (5.3 row 6).
          <span className="min-w-0 truncate text-rail-ink-2">{say('start', { n: manager.generation })}</span>
        )}
        {fact && <span className={cn('min-w-0 truncate', RAIL_TONE[fact.tone])}>{t('agent.beside', { fact: words(fact) })}</span>}
        {l.acts.includes('startAgain') && (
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
      {cut && <span className={cn('text-xs', RAIL_TONE[cut.tone])} data-cut-off="">{words(cut)}</span>}
      {l.note && <span className="text-xs text-rail-ink-2" data-note="">{words(l.note)}</span>}
      {manager.file_refusal && <span className={cn('text-xs', RAIL_TONE.hold)}>{say(`beside.${manager.file_refusal}`)}</span>}
      {w.error !== null && <RefusalLine error={w.error} dark />}
    </div>
  )
}
