// One agent's line in the list (page.md 5.3): its mark, name, role and start number, its state in
// words with what stands beside it, and the quiet lines under it (what waits for it, the user's
// stops and closes, its previous run's leftovers, a worker's sentence, a blind worker's task).
// On hover or focus its facts; "copy id". A click shows its output beside the list.
import { useEffect, useReducer } from 'react'
import { cn } from '@/lib/utils'
import { hasText } from '@/i18n/next'
import { CopyButton } from '@/ui/CopyButton'
import { Tip } from '@/ui/Tip'
import { Who } from '@/agents/Mark'
import type { Agent, Task, TeamState } from '../api/types'
import { PICKED, TONE } from '../app/roles'
import { shortTime } from '../projects/ManagerLine'
import { useMinute } from '../lib/clock'
import { held, line, orderWords, roleKey, STUCK_AFTER_MS, unusable, waitingCount, type NameOf, type Words } from './line'
import { LineActs } from './acts'
import { useAgentsText, useSince } from './text'

export interface LineProps {
  agent: Agent
  team: TeamState | null | undefined
  /** The intent's number, for a task's name `i14#5`. */
  intentNo: number
  tasks: Task[]
  nameOf: NameOf
  picked: boolean
  onPick: () => void
  /** Opens what waits for it (the waiting list, in the output view). */
  onWaiting?: () => void
  /** Opens a message in the conversation (the one it is held at). */
  onMessage?: (message: string) => void
}

export function AgentLine({ agent: a, team, intentNo, tasks, nameOf, picked, onPick, onWaiting, onMessage }: LineProps) {
  const { t, lang, when } = useAgentsText()
  const since = useSince()
  const l = line(a, team, nameOf)
  const fact = unusable(a)
  const h = held(a)
  const waiting = waitingCount(a)
  // "held … for 6 min" is counted on the page: the one clock, only while it is drawn.
  useMinute(h !== null)
  const stuck = useStuck(h?.since ?? null)
  const say = (w: Words) => t(w.key as never, timed(w.values, lang))
  const blindTask = a.blind ? tasks.find(x => x.id === a.blind) : undefined
  const facts = [
    a.harness && t('facts.harness', { harness: a.harness }),
    a.model && t('facts.asked', { model: a.model }),
    a.runs_model ? t('facts.runs', { model: a.runs_model, version: a.runs_version ?? '' }) : t('facts.notReported'),
    t('facts.since', { since: when(a.state_since_ms) }),
  ].filter(Boolean)
  return (
    <li className={cn('group relative border-b border-line px-4 py-2.5', picked && PICKED)} data-agent={a.id} data-row={a.situation.row}>
      <div className="flex min-w-0 items-center gap-2">
        <Who name={a.name} live={a.state === 'working'} />
        <Tip text={<span className="whitespace-pre-line">{facts.join('\n')}</span>}>
          <button type="button" className={cn('min-w-0 truncate text-left text-sm', picked && 'picked-title')} aria-current={picked || undefined} onClick={onPick} data-pick="">
            {a.name}
          </button>
        </Tip>
        <span className="flex-none text-xs text-ink-2">{t(roleKey(a) as never)}</span>
        <span className="flex-none font-mono text-[11px] text-ink-2 tabular-nums" data-start="">{t('start', { n: a.generation })}</span>
        <CopyButton text={a.id} aria={t('facts.copyId')} className="ml-auto opacity-0 group-hover:opacity-100 focus-visible:opacity-100" />
      </div>
      <p className="mt-1 flex flex-wrap items-baseline gap-x-1.5 text-xs" data-says="">
        {l.says && <span className={TONE[l.tone]}>{say(l.says)}</span>}
        {l.closing && <OrderWords order={l.closing} />}
        {fact && <span className={TONE[fact.tone]} data-beside="">· {say(fact)}</span>}
      </p>
      {h && (
        <p className="mt-0.5 text-xs text-ink" data-held="">
          {/* The message a link (5.3): to it in the conversation, as a waiting row's. */}
          <button type="button" className="text-left underline decoration-dotted underline-offset-2" onClick={() => onMessage?.(h.message)} data-message-link={h.message}>
            {t('held', { time: since(h.since) })}
          </button>
          {h.behind > 0 && (
            <>
              {'; '}
              <button type="button" className="underline decoration-dotted underline-offset-2" onClick={onWaiting}>
                {t('behind', { count: h.behind })}
              </button>
            </>
          )}
          {stuck && (
            <span className={cn('ml-1.5', TONE.hold)} data-stuck="">
              {t('stuck')}
            </span>
          )}
        </p>
      )}
      {!h && waiting > 0 && (
        <p className="mt-0.5 text-xs" data-waiting="">
          <button type="button" className="text-ink-2 underline decoration-dotted underline-offset-2" onClick={onWaiting}>
            {t('waiting', { count: waiting })}
          </button>
        </p>
      )}
      {(a.orders ?? [])
        .filter(o => o.kind === 'stop' || l.closing?.id !== o.id)
        .map(o => (
          <p key={o.id} className="mt-0.5 text-xs text-ink-2" data-order={o.kind}>
            {t(`order.${o.kind}` as never, { turn: o.turn ?? '' })} <OrderWords order={o} />
          </p>
        ))}
      {a.leftovers !== undefined && a.leftovers > 0 && (
        // Its leftovers are listed, with their end, in its output (5.3).
        <button type="button" className={cn('mt-0.5 block text-left text-xs underline decoration-dotted underline-offset-2', TONE.hold)} onClick={onPick} data-leftovers="">
          {t('leftovers', { count: a.leftovers })}
        </button>
      )}
      {l.note && <p className="mt-0.5 text-xs text-ink-2">{say(l.note)}</p>}
      {a.blind && (
        <p className="mt-0.5 flex gap-1.5 text-xs text-ink-2" data-blind="">
          <span className="rounded-sm bg-sunken px-1">{t('blind.tag')}</span>
          {blindTask?.state === 'delivered' ? t('blind.delivered') : t('blind.madeFor', { task: blindTask ? `i${intentNo}#${blindTask.no}` : a.blind })}
        </p>
      )}
      <LineActs agent={a} acts={l.acts} onPick={onPick} />
    </li>
  )
}

/** A stop's or a close's words (section 9): its reason's when it ended with one. */
function OrderWords({ order }: { order: Parameters<typeof orderWords>[0] }) {
  const { t } = useAgentsText()
  const w = orderWords(order)
  const key = w.reason && hasText('agents', w.reason) ? w.reason : w.word
  return (
    <span className="text-ink-2" data-word={order.word}>
      {t(key as never)}
    </span>
  )
}

/** A time value written out: `since` (milliseconds) as the hour today, else the day. */
function timed(values: Words['values'], lang: string) {
  if (!values) return undefined
  const out: Record<string, string | number> = { ...values }
  if (typeof out.since === 'number') out.since = shortTime(out.since, lang)
  return out
}

/** Whether a message begun at `since` has stayed unconfirmed past 30 s: one timeout set for that moment, no poll. */
function useStuck(since: number | null): boolean {
  const [, redraw] = useReducer((n: number) => n + 1, 0)
  const left = since === null ? null : since + STUCK_AFTER_MS - Date.now()
  useEffect(() => {
    if (left === null || left <= 0) return
    const timer = setTimeout(redraw, left)
    return () => clearTimeout(timer)
  }, [since, left !== null && left <= 0])
  return left !== null && left <= 0
}
