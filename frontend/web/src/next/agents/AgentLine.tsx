// One agent's line in the list (page.md 5.3): its mark, name, role and start number, its state in
// words with what stands beside it, and the quiet lines under it (what waits for it, the user's
// stops and closes, its previous run's leftovers, a worker's sentence, a blind worker's task).
// On hover or focus its facts; "copy id". A click shows its output beside the list.
import { visible } from '@/content/visible'
import { useEffect, useReducer, useRef, useState, type ReactElement, type SyntheticEvent } from 'react'
import { cn } from '@/lib/utils'
import { hasText } from '@/i18n/next'
import { CopyButton } from '@/ui/CopyButton'
import { Tip } from '@/ui/Tip'
import { Who } from '@/agents/Mark'
import { useAct } from '../api/act'
import * as calls from '../api/calls'
import type { Agent, Machine, TaskRow } from '../api/wire'
import { PICKED, TONE } from '../app/roles'
import { useMinute } from '../lib/clock'
import { held, line, orderWords, roleKey, STUCK_AFTER_MS, timed, unusable, waitingCount, type NameOf, type Words } from './line'
import { LineActs } from './acts'
import { useAgentsText, useSince } from './text'

export interface LineProps {
  agent: Agent
  machines?: Machine[]
  /** The intent's number, for a task's name `i14#5`. */
  intentNo: number
  tasks: TaskRow[]
  nameOf: NameOf
  picked: boolean
  onPick: () => void
  /** Opens what waits for it (the waiting list, in the output view). */
  onWaiting?: () => void
  /** Opens a message in the conversation (the one it is held at). */
  onMessage?: (message: string) => void
}

export function AgentLine({ agent: a, machines, intentNo, tasks, nameOf, picked, onPick, onWaiting, onMessage }: LineProps) {
  const { t, lang, when } = useAgentsText()
  const since = useSince()
  const { held: pressed, press } = useHeldWhilePressed()
  const w = useAct()
  const l = line(a, nameOf, machines)
  const fact = unusable(a)
  const h = held(a)
  const waiting = waitingCount(a)
  // "held … for 6 min" is counted on the page: the one clock, only while it is drawn.
  useMinute(h !== null)
  const stuck = useStuck(h?.since ?? null)
  const say = (w: Words) => visible(t(w.key as never, timed(w.values, lang)))
  const blindTask = a.blind ? tasks.find(x => x.id === a.blind) : undefined
  const facts = [
    a.harness && t('facts.harness', { harness: visible(a.harness) }),
    a.model && t('facts.asked', { model: visible(a.model) }),
    a.runs_model ? t('facts.runs', { model: visible(a.runs_model), version: visible(a.runs_version ?? '') }) : t('facts.notReported'),
    t('facts.since', { since: when(a.state_since_ms) }),
  ].filter(Boolean)
  const shown = (
    <li
      className={cn('group relative border-b border-line px-4 py-2.5', picked && PICKED)}
      data-agent={a.id}
      data-row={a.situation.row}
      onPointerDown={e => e.button === 0 && press(e.pointerId, e, shown)}
      onKeyDown={e => e.key === ' ' && press(e.key, e, shown)}
    >
      <div className="flex min-w-0 items-center gap-2">
        <Who name={a.name} live={a.state === 'working'} />
        <Tip text={<span className="whitespace-pre-line">{facts.join('\n')}</span>}>
          <button type="button" className={cn('min-w-0 truncate text-left text-sm', picked && 'picked-title')} aria-current={picked || undefined} onClick={onPick} data-pick="">
            {visible(a.name)}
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
        {a.file_refusal && <span className={TONE.hold}>· {t(`beside.${a.file_refusal}`)}</span>}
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
      <LineActs
        agent={a}
        busy={w.busy}
        error={w.error}
        acts={l.acts}
        onStop={() => void w.run(() => calls.stopTurn(a.id, { generation: a.generation, turn: a.turn }))}
        onStartAgain={() => void w.run<unknown>(() => (a.role === 'manager' ? calls.startManagerAgain(a.project) : calls.startTeamAgain(a.intent!)))}
        onPick={onPick}
      />
    </li>
  )
  return pressed ?? shown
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

/**
 * The line as it was drawn when it was pressed (page.md 10), while any press that began on a
 * button of it is down: nothing moves from under the pointer, and a click acts on what was seen.
 */
function useHeldWhilePressed() {
  // What is down: a pointer by its id, or Space (which acts when it is let go), and on which button.
  const down = useRef(new Map<unknown, Element>()).current
  const [held, setHeld] = useState<ReactElement | null>(null)
  useEffect(() => {
    if (!held) return
    const end = (e: Event) => {
      const by = e.type === 'keyup' ? (e as KeyboardEvent).key : (e as PointerEvent).pointerId
      // Chromium lets a Space pressed on one button act on another that the mouse holds.
      if (by === ' ' && !down.get(by)?.contains(e.target as Node)) e.preventDefault()
      // A context menu or another window takes every release; the focus moving within the page none.
      if (e.type === 'contextmenu' || (e.type === 'blur' && !(e.target instanceof Node))) down.clear()
      else down.delete(by)
      // The click comes with the release, in the same task: after it.
      setTimeout(() => down.size === 0 && setHeld(null))
    }
    const ends = ['pointerup', 'pointercancel', 'keyup', 'contextmenu', 'blur']
    for (const x of ends) window.addEventListener(x, end, true)
    return () => {
      for (const x of ends) window.removeEventListener(x, end, true)
    }
  }, [held])
  const press = (by: unknown, e: SyntheticEvent, shown: ReactElement) => {
    const button = (e.target as Element).closest('button')
    // A dialog's buttons are not the line's, though their events come through it.
    if (!button || !e.currentTarget.contains(button)) return
    down.set(by, button)
    setHeld(h => h ?? shown)
  }
  return { held, press }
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
