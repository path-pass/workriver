// A project's schedules (page.md 6.1): what its manager is told at a time of the day or every few
// hours, in the user's words. Each with its rule, when it is due and how its last run ended; run
// now, pause and resume on the row, change and delete behind its "⋯". The rows stay where they are
// until the user acts: one made elsewhere waits behind "N new", one deleted there says so. Above
// them, what the manager suggests (Suggestion.tsx).
import { useEffect, useState } from 'react'
import { Ellipsis, Plus } from 'lucide-react'
import { visible } from '@/content/visible'
import { contentLang } from '@/i18n'
import { cn } from '@/lib/utils'
import { ActionItem, ActionMenu } from '@/ui/ActionMenu'
import { Tip } from '@/ui/Tip'
import { Button } from '@/ui/primitives/button'
import { useAct } from '../api/act'
import * as calls from '../api/calls'
import { notRead, type Receipt } from '../api/client'
import type { LiveRead } from '../api/useLive'
import type { LastRun, ProjectSchedules, Schedule } from '../api/wire'
import { FailedRead, Placeholder, RefusalLine } from '../app/frames'
import { useOpening, useOpenMessage } from '../app/openMessage'
import { PICKED, TONE } from '../app/roles'
import { useSaidWords } from '../chat/StateLine'
import { useChatText } from '../chat/text'
import { useMinute } from '../lib/clock'
import { useKept } from '../lib/kept'
import { usePress } from '../lib/press'
import { ActDialog } from './forms'
import { Earlier, EmptyRules, ScheduleForm } from './ScheduleForm'
import { called, failed, runs } from './schedule'
import { Suggestion, useLedHere } from './Suggestion'
import { useProjectsText } from './text'

/** How long "Run now" stays off after a press, whatever is read meanwhile. */
const HELD = 5000

/** `at`: the one the view was opened for, by the card of its suggestion. */
export function Schedules({ project, live, at }: { project: string; live: LiveRead<ProjectSchedules>; at?: string }) {
  const { t } = useProjectsText()
  // What a write of this view answered holds until the next read.
  const [wrote, setWrote] = useState<{ over: ProjectSchedules; now: ProjectSchedules } | null>(null)
  const now = live.data && wrote?.over === live.data ? wrote.now : live.data
  // An answered one stays and says what became of it: the next one does not come under the pointer.
  const waiting = useKept(now?.waiting, s => s.id, at)
  const kept = useKept(now?.items, s => s.id, at)
  const came = waiting.came.length + kept.came.length
  // Accepted here, the view stays at its suggestion.
  const row = waiting.shown.some(s => s.row.id === at) ? undefined : at
  // Read alone before the lists had it, it comes to its place in them, where it is answered.
  for (const l of [waiting, kept]) if (row !== undefined && l.came.includes(row)) l.again()
  const [adding, setAdding] = useState(false)
  if (now === undefined) return live.error !== undefined ? <FailedRead error={live.error} retry={live.retry} /> : <Placeholder />
  const answered = (r: Receipt<ProjectSchedules>) => {
    if (!notRead(r)) setWrote({ over: live.data!, now: r })
  }
  return (
    <div className="min-h-0 flex-1 overflow-y-auto" data-schedules="">
      <div className="@container/schedules mx-auto flex max-w-[860px] flex-col gap-2 px-5 py-4">
        <div className="flex items-center gap-3">
          <EmptyRules project={project} />
          <button type="button" className={cn('ml-auto flex-none text-xs text-ink underline underline-offset-2', came === 0 && 'invisible')} data-fresh="" onClick={() => (waiting.again(), kept.again())}>
            {t('putOff.fresh', { count: came })}
          </button>
          <Button size="xs" variant="outline" onClick={() => setAdding(true)} data-add-schedule="">
            <Plus aria-hidden size={12} />
            {t('schedules.add')}
          </Button>
        </div>
        {adding && (
          <ScheduleForm
            project={project}
            onCancel={() => setAdding(false)}
            onSaved={r => {
              setAdding(false)
              answered(r)
              // In the order made, the newest is the last.
              const made = notRead(r) ? r.written.schedule : r.items.at(-1)?.id
              if (typeof made === 'string') kept.own(made, 'comes')
            }}
          />
        )}
        {row !== undefined && !kept.shown.some(s => s.row.id === row) && <Suggestion key={row} project={project} id={row} at />}
        {waiting.shown.map(({ row: s, settled }) => (
          <Suggestion
            key={s.id}
            project={project}
            id={s.id}
            was={s}
            waits={!settled}
            at={s.id === at}
            onAnswer={(r, accepted) => {
              answered(r)
              if (accepted) kept.own(s.id, 'comes')
            }}
          />
        ))}
        {kept.shown.length === 0 ? (
          <p className="py-3 text-sm text-ink-2">{t('rules.never')}</p>
        ) : (
          <ol className="flex flex-col">
            {kept.shown.map(({ row: s, settled }) => (
              <Row key={s.id} project={project} schedule={s} at={s.id === row} gone={settled} onAnswer={answered} onDeleted={() => kept.own(s.id, 'goes')} />
            ))}
          </ol>
        )}
      </div>
    </div>
  )
}

/** One schedule. `at`: the view was opened for it; `gone`: it was deleted elsewhere. */
function Row({ project, schedule: s, at, gone, onAnswer, onDeleted }: { project: string; schedule: Schedule; at: boolean; gone: boolean; onAnswer: (r: Receipt<ProjectSchedules>) => void; onDeleted: () => void }) {
  const { t } = useProjectsText()
  const act = useAct()
  const [open, setOpen] = useState<'change' | 'delete' | null>(null)
  const [held, setHeld] = useState(false)
  useEffect(() => {
    if (!held) return
    const off = setTimeout(() => setHeld(false), HELD)
    return () => clearTimeout(off)
  }, [held])
  const li = useLedHere<HTMLLIElement>(s.id, at)
  const paused = s.state === 'paused'
  const next = <Next schedule={s} gone={gone} />
  const answered = (done: { value: Receipt<ProjectSchedules> } | null) => done && onAnswer(done.value)
  // What the button said when the press began, whatever is read before it ends.
  const run = usePress(s.last?.message ?? null, !(gone || held || act.busy || paused || runs(s.last)), last => {
    setHeld(true)
    void act.run(() => calls.runSchedule(s.id, last)).then(answered)
  })
  const turn = usePress<'pause' | 'resume'>(paused ? 'resume' : 'pause', !(gone || act.busy), to => void act.run(() => calls.setSchedule(s.id, to)).then(answered))
  if (open === 'change') {
    return (
      <li ref={li} className="border-b border-line py-2" data-schedule={s.id}>
        <ScheduleForm project={project} schedule={s} next={next} onCancel={() => setOpen(null)} onSaved={r => (setOpen(null), onAnswer(r))} />
      </li>
    )
  }
  return (
    <li ref={li} tabIndex={-1} aria-current={at || undefined} className={cn('flex flex-col gap-1 border-b border-line py-2.5 outline-none', at && cn(PICKED, 'pl-2.5'))} data-schedule={s.id}>
      <div className="flex items-center gap-1">
        <b className="picked-title mr-auto min-w-0 truncate text-sm font-[600]" lang={contentLang(s.text)}>{visible(called(s.text))}</b>
        <Button
          size="xs"
          variant="outline"
          disabled={gone || held || act.busy || paused || runs(s.last)}
          {...run.handlers}
        >
          {t('schedules.run')}
        </Button>
        <Tip text={paused || s.last === null ? null : <div><Earlier schedule={s} /></div>}>
          {/* The same place for both, as wide as the longer: a second click is the same button's. */}
          <Button size="xs" variant="ghost" className="grid" disabled={gone || act.busy} {...turn.handlers} onClick={e => e.detail <= 1 && turn.handlers.onClick(e)}>
            {(['pause', 'resume'] as const).map(a => <span key={a} className={cn('col-start-1 row-start-1', (a === 'resume') !== paused && 'invisible')}>{t(`schedules.${a}`)}</span>)}
          </Button>
        </Tip>
        <ActionMenu
          busy={act.busy}
          align="end"
          className="w-40"
          trigger={
            <button type="button" disabled={gone} aria-label={t('todos.menu', { title: visible(called(s.text)) })} className="flex h-6 w-6 flex-none items-center justify-center rounded-[5px] text-ink-2 hover:bg-sunken hover:text-ink disabled:opacity-50">
              <Ellipsis aria-hidden size={14} />
            </button>
          }
          items={
            <>
              <ActionItem onAct={() => setOpen('change')}>{t('schedules.change')}</ActionItem>
              <ActionItem onAct={() => setOpen('delete')}>{t('schedules.delete')}</ActionItem>
            </>
          }
        />
      </div>
      <div className="grid gap-x-4 gap-y-0.5 text-xs text-ink-2 @md/schedules:grid-cols-2">
        <span className="min-w-0 wrap-anywhere" data-rule="">
          {s.rule.kind === 'daily' ? t('schedules.daily', { time: visible(s.rule.at), zone: visible(s.rule.zone) }) : t('schedules.every', { count: s.rule.minutes / 60 })}
        </span>
        <span className="truncate">{next}</span>
        <Last last={s.last} />
      </div>
      {act.error !== null && <RefusalLine error={act.error} />}
      {open === 'delete' && (
        <ActDialog
          open
          onOpenChange={o => !o && setOpen(null)}
          title={t('schedules.deleteTitle')}
          ask={called(s.text)}
          submit={t('schedules.delete')}
          danger
          onSubmit={async () => {
            onAnswer(await calls.setSchedule(s.id, 'delete'))
            onDeleted()
          }}
        >
          <div className="flex flex-col gap-1 text-sm text-ink-2"><Earlier schedule={s} /></div>
        </ActDialog>
      )}
    </li>
  )
}

/** When it is due; a paused one is not. */
function Next({ schedule: s, gone }: { schedule: Schedule; gone: boolean }) {
  const { t, when } = useProjectsText()
  const now = useMinute(s.next_at_ms !== null)
  if (gone) return t('schedules.deleted')
  if (s.next_at_ms === null) return t('schedules.paused')
  return s.next_at_ms <= now && runs(s.last) ? t('schedules.due') : t('schedules.next', { when: when(s.next_at_ms) })
}

/** Its last run: when it was sent, and where it is or how it ended; it opens the run. */
function Last({ last }: { last: LastRun | null }) {
  const { t, when } = useProjectsText()
  const { t: chat } = useChatText()
  const words = useSaidWords()
  const run = useOpening(useOpenMessage())
  if (last === null) return <span>{t('schedules.notRun')}</span>
  const { take_back } = last.said
  const how = [words(last.said), take_back === 'asked' && chat('takeBack.asked'), take_back === 'too_late' && chat('takeBack.tooLate')]
  const said = visible(t('schedules.last', { when: when(Date.parse(last.sent_at)), how: how.filter(Boolean).join(' · ') }))
  return (
    <div className="@md/schedules:col-span-2 min-w-0">
      <button type="button" title={said} className={cn('block max-w-full truncate underline underline-offset-2 hover:text-ink', failed(last) && TONE.hold)} onClick={() => run.open(last.message)}>{said}</button>
      {run.refused !== null && <RefusalLine error={run.refused} />}
    </div>
  )
}
