// What an agent's line says, in words (page.md 5.3): its state; how the user's last act on it
// ended, when it did not do what was asked; that it may be stuck; then every other fact in one
// order. The line draws them cut in fixed places, the state block and the name's hint whole.
import { useEffect, useReducer } from 'react'
import { visible } from '@/content/visible'
import { hasText } from '@/i18n/next'
import { useRefusalWords } from '../app/frames'
import { TONE } from '../app/roles'
import type { Agent, Machine, Order, TaskRow } from '../api/wire'
import { useMinute } from '../lib/clock'
import type { Acted } from './acted'
import { cutOff, held, line, orderWords, outcome, STUCK_AFTER_MS, unreached, unusable, waitingCount, written, type NameOf, type Words } from './line'
import { useAgentsText, useCause, useSince } from './text'

/** What the words of an agent are made of. */
export interface About {
  agent: Agent
  machines?: Machine[]
  /** The intent's number, for a task's name `i14#5`. */
  intentNo: number
  tasks: TaskRow[]
  nameOf: NameOf
  acted: Acted
}

export interface Said {
  id: string
  text: string
  /** The class of its colour. */
  tone: string
}

const QUIET = 'text-ink-2'

export function useSaid({ agent: a, machines, intentNo, tasks, nameOf, acted }: About) {
  const { t, lang } = useAgentsText()
  const since = useSince()
  const cause = useCause()
  const refusal = useRefusalWords()
  const l = line(a, nameOf, machines)
  const h = held(a)
  // "held … for 6 min" is counted on the page: the one clock, only while it is drawn.
  useMinute(h !== null)
  const stuck = useStuck(h?.since ?? null)
  const say = (w: Words) => visible(t(w.key as never, written(w.values, lang, cause)))
  const ordered = (o: Order) => {
    const w = orderWords(a, o)
    return t((w.reason && hasText('agents', w.reason) ? w.reason : w.word) as never)
  }
  const order = (o: Order) => `${t(`order.${o.kind}` as never, { turn: o.turn ?? '' })} ${ordered(o)}`

  const last = acted.error === null ? outcome(a, acted.past) : null
  const failed = acted.error !== null ? refusal(acted.error) : last?.kind === 'not_done' ? order(last.order) : null
  const beside = [cutOff(a, machines), unusable(a)].map(f => f && { id: f.key, text: say(f), tone: TONE[f.tone] })
  // The close of "closing…" is said with the state, the last act's with how it ended.
  const orders = (a.orders ?? []).filter(o => o.id !== last?.order.id && !(o.kind === 'close' && l.closing?.id === o.id))
  const unheard = (o: Order) => unreached(a, o)
  const blind = a.blind ? tasks.find(x => x.id === a.blind) : undefined
  // Until this start's own close is recorded, the outcome belongs to a previous run.
  const missed = a.close_outcome?.incomplete
  const atClose = a.closed_generation === a.generation
  const incomplete = missed?.length ? {
    id: 'incomplete',
    text: visible(t(atClose ? 'beside.atClose' : 'beside.beforeStart', { details: missed.join(' · ') })),
    tone: TONE.hold,
  } : null
  const facts: Said[] = [
    atClose && incomplete,
    failed !== null && { id: 'why', text: failed, tone: 'text-ink' },
    ...orders.filter(unheard).map(o => ({ id: o.id, text: order(o), tone: TONE.hold })),
    h && { id: 'held', text: t('held', { time: since(h.since) }), tone: 'text-ink' },
    ...beside,
    a.file_refusal && { id: 'file', text: t(`beside.${a.file_refusal}`), tone: TONE.hold },
    !atClose && incomplete,
    !!a.leftovers && { id: 'leftovers', text: t('leftovers', { count: a.leftovers }), tone: TONE.hold },
    ...orders.filter(o => !unheard(o)).map(o => ({ id: o.id, text: order(o), tone: QUIET })),
    l.note && { id: 'note', text: say(l.note), tone: QUIET },
    a.blind && {
      id: 'blind',
      text: `${t('blind.tag')}: ${blind?.state === 'delivered' ? t('blind.delivered') : t('blind.madeFor', { task: blind ? `i${intentNo}#${blind.no}` : a.blind })}`,
      tone: QUIET,
    },
  ].filter(f => !!f)

  const state = l.says && { id: 'state', text: l.closing ? `${say(l.says)} ${ordered(l.closing)}` : say(l.says), tone: TONE[l.tone] }
  const ends = failed !== null ? { id: 'not_done', text: t('notDone'), tone: `font-[600] ${TONE.hold}` } : last && { id: 'turn_ended', text: t('turnEnded', { turn: last.order.turn ?? '' }), tone: 'font-[600] text-ink' }
  const ended = failed !== null ? { id: 'not_done', text: t('notDoneWhy', { why: failed }), tone: TONE.hold } : last && { id: 'turn_ended', text: order(last.order), tone: 'text-ink' }
  const waiting = waitingCount(a)
  const whole = [state, ended, stuck && { id: 'stuck', text: t('stuckWhole'), tone: TONE.hold }, ...facts.filter(f => f.id !== 'why'), waiting > 0 && { id: 'waiting', text: t('waiting', { count: waiting }), tone: QUIET }].filter(f => !!f)
  return {
    acts: l.acts,
    state,
    ended: ends,
    stuck: stuck ? t('stuck') : null,
    facts,
    /** Everything, in the order it is read. */
    whole,
    /** What is told when it appears. `facts` changes when any of `all` does, not when only a counted time moves on. */
    news: { ended: ended?.text ?? null, stuck, facts: whole.map(f => (f.id === 'held' ? h!.message : f.text)).join('\n'), all: whole.map(f => f.text).join('\n') },
    held: h,
    waiting,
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
