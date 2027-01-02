// A schedule the manager suggests (page.md 6.1, W44): whose words they are, the words whole, their
// rule with what it comes to, and the answer, in the order they are to be read. Answered, here or
// elsewhere, it stays in its place and says what became of it; one that was accepted is shown as the
// schedule now is, no more as the manager's words.
import { useEffect, useRef, type MouseEvent } from 'react'
import { visible, visibleStrict } from '@/content/visible'
import { contentLang } from '@/i18n'
import { cn } from '@/lib/utils'
import { Button } from '@/ui/primitives/button'
import { useAct } from '../api/act'
import * as calls from '../api/calls'
import type { Receipt } from '../api/client'
import { useLive } from '../api/useLive'
import type { ProjectSchedules, Schedule } from '../api/wire'
import { FailedRead, Placeholder, RefusalLine } from '../app/frames'
import { useOpening, useOpenMessage } from '../app/openMessage'
import { TONE } from '../app/roles'
import { useLedTo } from '../app/route'
import { useAgents } from '../chat/agents'
import { BECAME, mostRuns, useFirstRun } from './schedule'
import { useProjectsText } from './text'

/** The element of schedule `id`, brought into view each time a card leads to it; `at`: it is the one led to now. */
export function useLedHere<E extends HTMLElement>(id: string, at: boolean) {
  const ref = useRef<E>(null)
  const show = () => {
    ref.current?.scrollIntoView({ block: 'nearest' })
    ref.current?.focus({ preventScroll: true })
  }
  useEffect(() => {
    if (at) show()
  }, [at])
  useLedTo(id, show)
  return ref
}

/** `waits`: it, while it waits; `was`: as it was last read waiting. Without `waits` it is read by its id, whatever became of it. */
export function Suggestion({ project, id, waits, was, at, onAnswer }: { project: string; id: string; waits?: Schedule; was?: Schedule; at: boolean; onAnswer?: (r: Receipt<ProjectSchedules>, accepted: boolean) => void }) {
  const { t, when } = useProjectsText()
  const now = useLive(waits ? null : `schedule:${project}:${id}`, ['projects'], () => calls.schedule(project, id))
  const s = waits ?? now.data ?? was
  const agents = useAgents(project)
  const act = useAct()
  const message = useOpening(useOpenMessage())
  const first = useFirstRun(project, waits ? waits.rule : null)
  const box = useLedHere<HTMLElement>(id, at)
  // The second click of a double click was aimed at what was here before.
  const answer = (accept: boolean) => async (e: MouseEvent) => {
    if (e.detail > 1) return
    const done = await act.run(() => calls.setSchedule(id, accept ? 'accept' : 'decline'))
    if (done) onAnswer?.(done.value, accept)
  }
  const state = waits ? 'proposed' : now.data?.state
  const by = s?.suggested
  return (
    <section ref={box} tabIndex={-1} aria-label={t('schedules.suggests')} className="flex flex-col gap-2 rounded-md border border-line bg-surface p-3 text-sm outline-none" data-suggestion={id}>
      {s === undefined ? (now.error !== undefined ? <FailedRead error={now.error} retry={now.retry} /> : <Placeholder rows={2} />) : (
        <>
          <p className="flex flex-wrap items-baseline gap-x-2">
            {by && (
              <>
                {t('schedules.by', { who: visible(agents.byId?.get(by.agent)?.name ?? t('rules.theManager')) })}
                <button type="button" className="text-xs text-you-ink underline underline-offset-2" onClick={() => message.open(by.message)}>{t('rules.message')}</button>
              </>
            )}
            {state && <span role="status" className={cn('ml-auto text-xs', state === 'proposed' ? TONE.you : 'text-ink-2')}>{state === 'deleted' ? t('schedules.deleted') : t(`schedules.became.${BECAME[state]}`)}</span>}
          </p>
          {message.refused !== null && <RefusalLine error={message.refused} />}
          <blockquote className="border-l-2 border-line pl-3 whitespace-pre-wrap wrap-anywhere" lang={contentLang(s.text)} data-words="">{visibleStrict(s.text)}</blockquote>
          <div className="text-xs">
            {s.rule.kind === 'daily' ? (
              <>
                <p>{t('schedules.daily', { time: visibleStrict(s.rule.at), zone: visibleStrict(s.rule.zone) })}</p>
                {/* Its room stays when it is answered elsewhere. */}
                {was && <p className="min-h-4">{first.at !== undefined && t('schedules.firstAccept', { when: when(first.at) })}</p>}
                {first.error !== undefined && <RefusalLine error={first.error} />}
              </>
            ) : (
              <>
                <p>{t(waits ? 'schedules.everyAccept' : 'schedules.every', { count: s.rule.minutes / 60 })}</p>
                <p className="text-ink-2">{t('schedules.upTo', { count: mostRuns(s.rule.minutes) })}</p>
              </>
            )}
          </div>
          {onAnswer && (
            <div className="flex flex-wrap items-center gap-2">
              <Button size="sm" disabled={!waits || act.busy} onClick={answer(true)}>{t('rules.accept')}</Button>
              <Button size="sm" variant="outline" disabled={!waits || act.busy} onClick={answer(false)}>{t('rules.decline')}</Button>
              <p className="min-w-0 flex-1 basis-60 text-xs text-ink-2">{t('schedules.asYours')}</p>
            </div>
          )}
          {act.error !== null && <RefusalLine error={act.error} />}
        </>
      )}
    </section>
  )
}
