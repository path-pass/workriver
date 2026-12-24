// One agent's line in the list (page.md 5.3): its mark, name, role and start number, its state in
// words with what stands beside it, and the quiet lines under it (what waits for it, the user's
// stops and closes, its previous run's leftovers, a worker's sentence, a blind worker's task).
// On hover or focus its facts; "copy id". A click shows its output beside the list.
import { visible } from '@/content/visible'
import { useEffect, useReducer, useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type MouseEvent, type PointerEvent as ReactPointerEvent, type ReactElement, type SyntheticEvent } from 'react'
import { cn } from '@/lib/utils'
import { hasText } from '@/i18n/next'
import { CopyButton } from '@/ui/CopyButton'
import { Tip } from '@/ui/Tip'
import { Who } from '@/agents/Mark'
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
  const press = usePress(a)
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
    <li className={cn('group relative border-b border-line px-4 py-2.5', picked && PICKED)} data-agent={a.id} data-row={a.situation.row} {...press.on(() => shown)}>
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
          <button type="button" className="text-left underline decoration-dotted underline-offset-2" onClick={e => onMessage?.(held(press.target(e))!.message)} data-message-link={h.message}>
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
      <LineActs agent={a} target={press.target} acts={l.acts} onPick={onPick} />
    </li>
  )
  return press.held ?? shown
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

/** A press on a button of the line: what the line was, and showed, when it began. */
interface Press {
  /** The pointer that pressed, or the key (Space, which acts when it is let go). */
  by: number | ' '
  button: Element
  agent: Agent
  shown: ReactElement
  over: boolean
}

/**
 * What the user acts on is what the line showed when the press began (page.md 10). `held` is the
 * line drawn then, while it is pressed: whatever changes, nothing moves from under the pointer.
 * `target` is the agent as it was then, for the click of that press, however late it comes and
 * whatever the line shows by then; for a click no press began (Enter), the agent as shown.
 */
function usePress(a: Agent) {
  const last = useRef<Press | null>(null)
  const [pressed, setPressed] = useState<Press | null>(null)
  useEffect(() => {
    if (!pressed) return
    // Its own release, or what takes it: a cancel, a context menu, another window. Not another
    // pointer's, another key's, nor the focus moving within the page.
    const ends = (e: Event) => {
      if (e.type === 'contextmenu') return true
      if (e.type === 'blur') return !(e.target instanceof Node)
      return e.type === 'keyup' ? pressed.by === ' ' && (e as KeyboardEvent).key === ' ' : (e as PointerEvent).pointerId === pressed.by
    }
    const end = (e: Event) => {
      if (!ends(e)) return
      // The click comes with the release, in the same task: after it.
      setTimeout(() => {
        pressed.over = true
        // No click of the key comes later.
        if (pressed.by === ' ' && e.type !== 'contextmenu' && last.current === pressed) last.current = null
        setPressed(p => (p === pressed ? null : p))
      })
    }
    const types = ['pointerup', 'pointercancel', 'keyup', 'contextmenu', 'blur']
    for (const x of types) window.addEventListener(x, end, true)
    return () => {
      for (const x of types) window.removeEventListener(x, end, true)
    }
  }, [pressed])
  const begin = (by: Press['by'], e: SyntheticEvent, shown: ReactElement) => {
    const button = (e.target as Element).closest('button')
    // A dialog's buttons are not the line's, though their events come through it.
    if (!button || !e.currentTarget.contains(button)) return
    if (last.current && !last.current.over && last.current.by !== by) return
    last.current = { by, button, agent: a, shown, over: false }
    setPressed(last.current)
  }
  return {
    held: pressed?.shown,
    target: (e: MouseEvent) => {
      const p = last.current
      // The click is the press's: of the button pressed, and a key's (it counts no clicks) for a key's.
      return p && (e.detail === 0) === (p.by === ' ') && p.button.contains(e.currentTarget) ? p.agent : a
    },
    on: (shown: () => ReactElement) => ({
      onPointerDown: (e: ReactPointerEvent) => void (e.button === 0 && begin(e.pointerId, e, shown())),
      onKeyDown: (e: ReactKeyboardEvent) => void (e.key === ' ' && !e.repeat && begin(' ', e, shown())),
    }),
  }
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
