// A message's state line (page.md 7.1, section 9): the words of its delivery, in the look of
// section 9's table, with what stands beside them. In full on the user's own message; quiet
// (smaller, the second ink) on a message an agent or the system sent to an agent, and only
// while it has not ended or when it ended in a failure (said.ts `form`).
import { useContext } from 'react'
import { visible } from '@/content/visible'
import { cn } from '@/lib/utils'
import type { Message } from '../api/messages'
import type { Beside, Said } from '../api/wire'
import * as calls from '../api/calls'
import { useAct } from '../api/act'
import { RefusalLine } from '../app/frames'
import { goToView } from '../app/route'
import { ShowWork } from '../app/showConversation'
import { useMinute } from '../lib/clock'
import { form, known, look, timed, type Look } from './said'
import { useChatText } from './text'

const INK: Record<Look, string> = {
  waiting: 'text-ink-2',
  unreachable: 'text-hold-ink',
  ended: 'text-ink-2',
  progress: 'text-amber-ink',
  effect: 'text-water-ink',
  failed: 'text-ink-2',
  unconfirmed: 'text-hold-ink',
  taken: 'text-ink-2 line-through',
}

/** The dot before the words: hollow, crossed, moving (in progress), or full. */
function Dot({ look }: { look: Look }) {
  return <span aria-hidden className={cn('said-dot', `said-dot-${look}`)} />
}

export function StateLine({ m }: { m: Message }) {
  const how = form(m)
  if (how === 'none') return null
  return <SaidLine m={m} s={m.delivery!} quiet={how === 'quiet'} />
}

/** What a delivery's line needs of the message it is on. */
type About = Pick<Message, 'id' | 'project' | 'place'>

/** Where a delivery is, or how it ended, in section 9's words. */
export function useSaidWords() {
  const { t } = useChatText()
  return (s: Said) => (s.reason === null ? t(`word.${s.word}`) : known(s.reason) ? t(`reason.${s.reason}`) : t('reason.other', { word: t(`word.${s.word}`), reason: s.reason }))
}

/** A delivery's words (section 9), of `m` or of something on it (an answer on its card). */
export function SaidLine({ m, s, quiet }: { m: About; s: Said; quiet: boolean }) {
  const { t, lang, waited, when } = useChatText()
  const words = useSaidWords()
  const show = useContext(ShowWork)
  useMinute(timed(s))
  const appearance = look(s)
  const since = s.since === null ? undefined : Date.parse(s.since)
  const parts: string[] = []
  // An answer has no place in line to say that it only waits its turn.
  parts.push(s.reason === null && s.kind === 'answer' && s.word === 'not_delivered' && appearance === 'waiting' ? t('answerWaits') : words(s))
  if (s.word === 'in_progress' && since !== undefined) parts.push(waited(since))
  if (s.beside) parts.push(beside(s.beside))
  if (s.word === 'not_delivered' && s.beside?.kind === 'place' && since !== undefined) parts.push(waited(since))
  return (
    <div
      className={cn('flex flex-wrap items-center gap-x-1.5', quiet ? 'text-2xs text-ink-2' : cn('text-xs', INK[appearance]))}
      data-state={s.word}
      data-quiet={quiet ? '' : undefined}
      title={since === undefined ? undefined : t(s.word === 'not_delivered' ? 'waiting' : 'begun', { time: when(since) })}
    >
      <Dot look={appearance === 'unreachable' ? 'waiting' : appearance} />
      <span>{visible(parts.join(' · '))}</span>
      {s.word === 'cannot_be_confirmed' && (
        <button type="button" className="underline underline-offset-2" onClick={() => {
          goToView(outputOf(m, s.agent))
          show()
        }}>
          {t('output')}
        </button>
      )}
      {!quiet && s.take_back === 'offered' && <TakeBack m={m} />}
      {!quiet && s.take_back === 'asked' && <span data-take-back="asked">· {t('takeBack.asked')}</span>}
      {!quiet && s.take_back === 'too_late' && <span data-take-back="too_late">· {t('takeBack.tooLate')}</span>}
    </div>
  )

  function beside(b: Beside): string {
    switch (b.kind) {
      case 'agent':
        return b.started ? t(`agent.${b.state}`) : t('agent.never')
      case 'unusable': {
        const at = when(b.since_ms)
        return b.reason === 'quota' || b.reason === 'sign_in' ? t(`unusable.${b.reason}`, { since: at }) : t('unusable.other', { reason: b.reason, since: at })
      }
      case 'machine_removed':
        return t('machineRemoved', { machine: b.machine })
      case 'machine_cut_off':
        return t('machineCutOff', { machine: b.machine })
      case 'place': {
        const ord = new Intl.PluralRules(lang, { type: 'ordinal' }).select(b.place)
        return t(`place.${ord === 'one' || ord === 'two' || ord === 'few' ? ord : 'other'}`, { n: b.place })
      }
      default:
        throw new Error(`a fact beside a state the service does not send: ${(b satisfies never as Beside).kind}`)
    }
  }
}

/** W25 on the user's own waiting message: one at a time, its refusal shown in place. */
function TakeBack({ m }: { m: About }) {
  const { t } = useChatText()
  const w = useAct()
  return (
    <>
      <button type="button" className="text-ink-2 underline underline-offset-2 hover:text-ink disabled:opacity-50" disabled={w.busy} onClick={() => void w.run(() => calls.takeBack(m.id))} data-take-back="offered">
        {t('takeBack.do')}
      </button>
      {w.error !== null && <RefusalLine error={w.error} />}
    </>
  )
}

/** Where an agent's output is: its intent's agents view, or a manager's in its project. */
function outputOf(m: About, agent: string) {
  const c = m.place.channel
  return c.kind === 'intent' ? { kind: 'intent' as const, project: m.project, intent: c.id, view: 'agents' as const, agent } : { kind: 'project' as const, project: m.project, view: 'manager' as const }
}
