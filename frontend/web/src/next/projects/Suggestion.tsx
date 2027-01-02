// A schedule the manager suggests (page.md 6.1, W44): whose words they are, the words whole, their
// rule with what it comes to, and the answer, in the order they are to be read. Answered, here or
// elsewhere, it stays in its place as it was and only says what became of it; one that was accepted
// is no more the manager's. What it is changed to later is its row's to show.
import { useEffect, useRef, useState, type MouseEvent } from 'react'
import { visible, visibleStrict } from '@/content/visible'
import { contentLang } from '@/i18n'
import { cn } from '@/lib/utils'
import { Button } from '@/ui/primitives/button'
import { useAct } from '../api/act'
import * as calls from '../api/calls'
import type { Receipt } from '../api/client'
import { useLive } from '../api/useLive'
import type { ProjectSchedules, Schedule, ScheduleState } from '../api/wire'
import { FailedLine, FailedRead, Placeholder, RefusalLine } from '../app/frames'
import { useOpening, useOpenMessage } from '../app/openMessage'
import { ROOM, TONE } from '../app/roles'
import { fromOutside, useLedTo } from '../app/route'
import { useAgents } from '../chat/agents'
import { typing } from '../lib/keys'
import { BECAME, mostRuns, useFirstRun } from './schedule'
import { FirstRun } from './ScheduleForm'
import { useProjectsText } from './text'

/** The element of schedule `id`, brought into view each time a card leads to it, with the focus unless the user types, and no ring when a notification did; `at`: it is the one led to now. */
export function useLedHere<E extends HTMLElement>(id: string, at: boolean) {
  const ref = useRef<E>(null)
  const show = () => {
    ref.current?.scrollIntoView({ block: 'nearest' })
    if (!typing(document.activeElement)) ref.current?.focus({ preventScroll: true, focusVisible: fromOutside() ? false : undefined })
  }
  useEffect(() => {
    if (at) show()
  }, [at])
  useLedTo(id, show)
  return ref
}

/** `was`: as it was last read waiting, and `waits`: it waits still. Else it is read by its id, whatever became of it. */
export function Suggestion({ project, id, was, waits = false, at, onAnswer }: { project: string; id: string; was?: Schedule; waits?: boolean; at: boolean; onAnswer?: (r: Receipt<ProjectSchedules>, accepted: boolean) => void }) {
  const { t } = useProjectsText()
  const now = useLive(waits ? null : `schedule:${project}:${id}`, ['projects'], () => calls.schedule(project, id))
  const s = was ?? now.data
  // What the user made of it here, before it is read.
  const [made, setMade] = useState<ScheduleState>()
  const state = now.data?.state ?? made ?? (waits ? 'proposed' : undefined)
  const open = waits && made === undefined
  const agents = useAgents(project)
  const act = useAct()
  const message = useOpening(useOpenMessage())
  const first = useFirstRun(project, open && was ? was.rule : null)
  const box = useLedHere<HTMLElement>(id, at)
  // The second click of a double click was aimed at what was here before.
  const answer = (accept: boolean) => async (e: MouseEvent) => {
    if (e.detail > 1) return
    const done = await act.run(() => calls.setSchedule(id, accept ? 'accept' : 'decline'))
    if (!done) return
    setMade(accept ? 'active' : 'declined')
    onAnswer?.(done.value, accept)
  }
  const says = (s: ScheduleState) => (s === 'deleted' ? t('schedules.deleted') : t(`schedules.became.${BECAME[s]}`))
  const longest = (Object.keys(BECAME) as ScheduleState[]).map(says).reduce((a, b) => (b.length > a.length ? b : a))
  const unread = state === undefined && now.error !== undefined
  return (
    <section ref={box} tabIndex={-1} aria-label={t('schedules.suggests')} className="flex flex-col gap-2 rounded-md border border-line bg-surface p-3 text-sm outline-none" data-suggestion={id}>
      {s === undefined ? (now.error !== undefined ? <FailedRead error={now.error} retry={now.retry} /> : <Placeholder rows={2} />) : (
        <>
          <div className="flex flex-wrap items-baseline gap-x-2">
            {s.suggested && (
              <span className={cn('contents', state && BECAME[state] === 'accepted' && 'invisible')}>
                <span>{t('schedules.by', { who: visible(agents.byId?.get(s.suggested.agent)?.name ?? t('rules.theManager')) })}</span>
                <button type="button" className="text-xs text-you-ink underline underline-offset-2" onClick={() => message.open(s.suggested!.message)}>{t('rules.message')}</button>
              </span>
            )}
            <span role="status" data-room={longest} className={cn(ROOM, 'ml-auto text-right text-xs', state === 'proposed' ? TONE.you : 'text-ink-2')}>{state && <span>{says(state)}</span>}</span>
          </div>
          {message.refused !== null && <RefusalLine error={message.refused} />}
          <blockquote className="border-l-2 border-line pl-3 whitespace-pre-wrap wrap-anywhere" lang={contentLang(s.text)} data-words="">{visibleStrict(s.text)}</blockquote>
          <div className="text-xs">
            {s.rule.kind === 'daily' ? (
              <>
                <p>{t('schedules.daily', { time: visibleStrict(s.rule.at), zone: visibleStrict(s.rule.zone) })}</p>
                {was && <FirstRun first={first} say="schedules.firstAccept" />}
              </>
            ) : (
              <>
                <p>{t(was ? 'schedules.everyAccept' : 'schedules.every', { count: s.rule.minutes / 60 })}</p>
                <p className="text-ink-2">{t('schedules.upTo', { count: mostRuns(s.rule.minutes) })}</p>
              </>
            )}
          </div>
          {onAnswer && (
            <div className="flex flex-wrap items-center gap-2">
              <Button size="sm" disabled={!open || act.busy || first.owed} onClick={answer(true)}>{t('rules.accept')}</Button>
              <Button size="sm" variant="outline" disabled={!open || act.busy} onClick={answer(false)}>{t('rules.decline')}</Button>
              <div className="grid min-w-0 flex-1 basis-60 text-xs text-ink-2 *:col-start-1 *:row-start-1">
                <p className={cn(unread && 'invisible')}>{t('schedules.asYours')}</p>
                {unread && <FailedLine error={now.error} retry={now.retry} />}
              </div>
            </div>
          )}
          {act.error !== null && <RefusalLine error={act.error} />}
        </>
      )}
    </section>
  )
}
