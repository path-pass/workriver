// A schedule made or changed, in its place (page.md 6.1, W42): the instruction, its rule, and
// what the rule comes to. A refusal stands beside what it is of.
import { useContext, useEffect, useId, useRef, useState, type FormEvent, type ReactNode } from 'react'
import { cn } from '@/lib/utils'
import { Button } from '@/ui/primitives/button'
import { Input } from '@/ui/primitives/input'
import { RadioGroup, RadioGroupItem } from '@/ui/primitives/radio-group'
import { useAct } from '../api/act'
import * as calls from '../api/calls'
import { Refused, type Receipt } from '../api/client'
import type { ProjectSchedules, Schedule, ScheduleRule } from '../api/wire'
import { FailedLine, RefusalLine } from '../app/frames'
import { ROOM } from '../app/roles'
import { changed, Choice, Field } from './forms'
import { RulesContext, useRules } from './rules'
import { INTERVALS, mostRuns, runs, sameRule, useFirstRun, type First } from './schedule'
import { useProjectsText } from './text'

/** What each refusal is of; any other stands by Save. */
const OF: Record<string, 'text' | 'time' | 'zone' | 'hours' | undefined> = {
  empty: 'text',
  'projects.schedule_too_long': 'text',
  'projects.schedule_time': 'time',
  'projects.schedule_no_next': 'time',
  'projects.schedule_zone': 'zone',
  'projects.schedule_every': 'hours',
}

const of = (e: unknown) => (e instanceof Refused ? OF[e.refusal.code] : undefined)

const here = () => Intl.DateTimeFormat().resolvedOptions().timeZone
const start = (kind: string): ScheduleRule => (kind === 'every' ? { kind, minutes: 60 } : { kind: 'daily', at: '08:00', zone: here() })

/** `schedule`: the one to change, as it is now; what the user leaves alone stays as it is. `next`: when it is due. */
export function ScheduleForm({ project, schedule, next, onSaved, onCancel }: { project: string; schedule?: Schedule; next?: ReactNode; onSaved: (r: Receipt<ProjectSchedules>) => void; onCancel: () => void }) {
  const { t, num } = useProjectsText()
  const act = useAct()
  const [written, setWritten] = useState<string | null>(null)
  const [put, setPut] = useState<ScheduleRule | null>(null)
  const text = written ?? schedule?.text ?? ''
  const rule = put ?? schedule?.rule ?? start('daily')
  // The time it has stays with its rule, and a paused one has none until it is resumed.
  const keeps = schedule && (schedule.state === 'paused' || sameRule(rule, schedule.rule))
  const first = useFirstRun(project, keeps ? null : rule)
  const form = useRef<HTMLFormElement>(null)
  const had = useRef<Element | null>(null)
  const time = useId()
  useEffect(() => form.current?.querySelector('textarea')?.focus(), [])

  // Saved or refused, its fields are open again: the focus goes back to where it was.
  useEffect(() => {
    if (!act.busy && document.activeElement === document.body) (had.current as HTMLElement | null)?.focus()
  }, [act.busy])

  // A first run that could not be told is refused beside what it is of, or else said in its own place.
  const misread = of(first.error) !== undefined
  const error = act.error ?? (misread ? first.error : null)
  const refusal = (at: ReturnType<typeof of>) => error !== null && of(error) === at && <RefusalLine error={error} />
  // What is put back to what the schedule has is not changed, and goes on as it is now.
  const write = (v: string) => {
    act.clear()
    setWritten(v === schedule?.text ? null : v)
  }
  const pick = (r: ScheduleRule) => {
    act.clear()
    setPut(schedule && sameRule(r, schedule.rule) ? null : r)
  }
  const submit = async (e: FormEvent) => {
    e.preventDefault()
    if (!text.trim() || first.owed) return
    had.current = document.activeElement
    const done = await act.run(() => (schedule ? calls.editSchedule(schedule.id, changed({ text: schedule.text, rule: schedule.rule }, { text, rule })) : calls.makeSchedule(project, { text, rule })))
    if (done) onSaved(done.value)
  }
  return (
    <form ref={form} onSubmit={submit} className="rounded-md border border-line bg-surface p-3" data-schedule-form={schedule ? 'change' : 'add'}>
      {/* While it is being saved it is what is saved: no change, no Cancel. The lists ask for it themselves: they open by the pointer going down, which a fieldset does not stop. */}
      <fieldset disabled={act.busy} className="flex min-w-0 flex-col gap-3">
        <div className="flex flex-col gap-1">
          <Field label={t('schedules.text')} value={text} onChange={write} lines={6} required />
          {refusal('text')}
        </div>
        <RadioGroup value={rule.kind} onValueChange={k => pick(schedule?.rule.kind === k ? schedule.rule : start(k))} className="flex gap-4">
          {(['daily', 'every'] as const).map(k => (
            <label key={k} className="flex items-center gap-2 text-sm">
              <RadioGroupItem value={k} />
              {t(`schedules.kind.${k}`)}
            </label>
          ))}
        </RadioGroup>
        <div className="grid grid-cols-[minmax(0,7.5rem)_minmax(0,18rem)] gap-x-3 gap-y-1">
          {rule.kind === 'daily' ? (
            <>
              <div className="flex flex-col gap-1">
                <label htmlFor={time} className="text-xs text-ink-2">{t('schedules.time')}</label>
                <Input id={time} type="time" required value={rule.at} onChange={e => pick({ ...rule, at: e.target.value })} />
              </div>
              <Choice label={t('schedules.zone')} disabled={act.busy} value={rule.zone} onChange={zone => pick({ ...rule, zone })} options={[...new Set([rule.zone, here(), 'UTC', ...Intl.supportedValuesOf('timeZone')])].map(z => ({ value: z, label: z }))} />
            </>
          ) : (
            <Choice label={t('schedules.hours')} disabled={act.busy} value={String(rule.minutes)} onChange={m => pick({ kind: 'every', minutes: Number(m) })} options={INTERVALS.map(m => ({ value: String(m), label: num(m / 60) }))} />
          )}
          <div className="col-span-2">{refusal('time')}{refusal('zone')}{refusal('hours')}</div>
        </div>
        <div className="min-h-5 text-sm" data-comes-to="">
          {keeps ? next
            : rule.kind === 'every' ? t('schedules.everySave', { count: rule.minutes / 60 })
            : <FirstRun first={misread ? { ...first, error: undefined } : first} say="schedules.firstSave" />}
          {rule.kind === 'every' && <p className="text-xs text-ink-2">{t('schedules.upTo', { count: mostRuns(rule.minutes) })}</p>}
        </div>
        <div className="flex flex-col gap-1 text-xs">
          <p className="text-ink-2">{t('schedules.notice')}</p>
          <EmptyRules project={project} />
        </div>
        {refusal(undefined)}
        <div className="flex flex-wrap items-end justify-end gap-2">
          {schedule && <div className="mr-auto flex min-w-0 flex-col gap-0.5 text-xs text-ink-2"><Earlier schedule={schedule} /><p>{t('schedules.newText')}</p></div>}
          <Button type="button" size="sm" variant="ghost" onClick={onCancel}>{t('form.cancel')}</Button>
          <Button type="submit" size="sm" disabled={!text.trim() || first.owed}>{t('form.save')}</Button>
        </div>
      </fieldset>
    </form>
  )
}

/** When a daily rule would first run, or that it could not be read, with another try. Its words have their room from the start, as wide as they come. */
export function FirstRun({ first, say }: { first: First; say: 'schedules.firstSave' | 'schedules.firstAccept' }) {
  const { t, when } = useProjectsText()
  return (
    <div className={ROOM} data-room={t(say, { when: when(new Date(2027, 11, 30, 22, 30).getTime()) })}>
      {first.error !== undefined ? <FailedLine error={first.error} retry={first.retry} /> : first.at !== undefined && <p>{t(say, { when: when(first.at) })}</p>}
    </div>
  )
}

/** What pausing, changing or deleting a schedule leaves of its earlier runs; nothing when it has not run. */
export function Earlier({ schedule }: { schedule: Schedule }) {
  const { t } = useProjectsText()
  if (schedule.last === null) return null
  return (
    <>
      <p>{t('schedules.goesOn')}</p>
      {runs(schedule.last) && <p>{t('schedules.askedBack')}</p>}
    </>
  )
}

/** The two texts of the rules that a run is worked by, each while it is empty, as a link to it; its room is kept. */
export function EmptyRules({ project }: { project: string }) {
  const { t } = useProjectsText()
  const { open } = useContext(RulesContext)
  const rules = useRules(project)
  return (
    <div className="flex flex-wrap gap-x-4 gap-y-1 text-xs">
      {(['leads', 'manager'] as const).map(a => (
        <button key={a} type="button" className={cn('text-left text-you-ink underline underline-offset-2', rules?.find(r => r.audience === a)?.text !== '' && 'invisible')} onClick={() => open(project, a)}>
          {t('schedules.emptyRules', { which: t(`rules.names.${a}`) })}
        </button>
      ))}
    </div>
  )
}
