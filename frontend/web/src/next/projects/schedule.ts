// What the page tells of a schedule (page.md 6.1): of its text, its rule and its last run.
import { useEffect } from 'react'
import * as calls from '../api/calls'
import { useLive } from '../api/useLive'
import type { LastRun, ScheduleRule } from '../api/wire'
import { useMinute } from '../lib/clock'

/** What a schedule is called: its text's first line with something in it, cut where no row is that wide. */
export function called(text: string): string {
  const line = [...(text.split('\n').find(l => l.trim() !== '') ?? '')]
  return line.length > 160 ? `${line.slice(0, 160).join('')}…` : line.join('')
}

/** The intervals there are, in minutes: half hours up to a day. */
export const INTERVALS = Array.from({ length: 48 }, (_, k) => 30 * (k + 1))

/** The most regular runs of an interval in 24 hours. */
export const mostRuns = (minutes: number) => Math.ceil(1440 / minutes)

export const sameRule = (a: ScheduleRule, b: ScheduleRule) =>
  a.kind === 'daily' ? b.kind === 'daily' && a.at === b.at && a.zone === b.zone : b.kind === 'every' && a.minutes === b.minutes

/** Whether the last run has not ended. */
export const runs = (last: LastRun | null) => last !== null && (last.said.word === 'not_delivered' || last.said.word === 'in_progress')

/** Whether the last run ended without the manager having worked by it. */
export const failed = (last: LastRun) => ['did_not_take_effect', 'not_delivered_ended', 'cannot_be_confirmed'].includes(last.said.word)

/** When a daily rule would first run, were it put in force now, by the service; asked again once it is past. */
export function useFirstRun(project: string, rule: ScheduleRule | null): { at?: number; error: unknown } {
  const daily = rule?.kind === 'daily' && rule.at !== '' ? rule : null
  const { data, error, retry } = useLive(daily && `first:${project}:${daily.at}:${daily.zone}`, [], () => calls.firstRun(project, daily!.at, daily!.zone))
  const now = useMinute(daily !== null)
  const past = data !== undefined && data.at_ms <= now
  useEffect(() => {
    if (past) retry()
  }, [past, now, retry])
  return { at: past ? undefined : data?.at_ms, error }
}
