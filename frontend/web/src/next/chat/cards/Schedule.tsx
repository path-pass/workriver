// The cards of a schedule (page.md 8.1): a run of it, and one the manager suggests. Both lead on:
// the schedules have what is due, and the suggestion is answered there alone, where it is shown whole.
import { cn } from '@/lib/utils'
import { TONE } from '../../app/roles'
import { goToSchedule } from '../../app/route'
import type { ScheduleState } from '../../api/wire'
import { BECAME } from '../../projects/schedule'
import { useProjectsText } from '../../projects/text'
import { MessageText } from '../Message'
import { useChatText } from '../text'
import type { Carded } from './Card'
import { Head, Link } from './Records'

/** What ends workriver's own words in a run; the instruction is after it. */
const INSTRUCTION = '\n\nThe instruction:\n'

/**
 * A run: the instruction as it was sent. Left out is the paragraph before it, which workriver writes
 * to the manager. A run is asked back by what is done to its schedule, so here it is only said.
 */
export function RunCard({ m }: { m: Carded }) {
  const { t } = useChatText()
  const { t: of } = useProjectsText()
  const start = m.text.indexOf(INSTRUCTION)
  const d = m.delivery
  const back = d?.word === 'taken_back' ? 'word.taken_back' : d?.take_back === 'asked' ? 'takeBack.asked' : d?.take_back === 'too_late' ? 'takeBack.tooLate' : null
  return (
    <>
      <Head>
        <span className="text-ink">{of('schedules.inForce')}</span>
        {back && <span data-take-back="">· {t(back)}</span>}
      </Head>
      <MessageText m={m} said={start < 0 ? '' : m.text.slice(0, start + INSTRUCTION.length)} />
    </>
  )
}

/** One the manager suggests, with its reason: whether it waits, or what became of it. */
export function SuggestedCard({ m, state }: { m: Carded; state: ScheduleState }) {
  const { t } = useChatText()
  const { t: of } = useProjectsText()
  const waits = state === 'proposed'
  return (
    <>
      <Head>
        <span className="text-ink">{of('schedules.suggests')}</span>
        <span className={cn(waits && TONE.you)}>· {of(`schedules.became.${BECAME[state]}`)}</span>
      </Head>
      <MessageText m={m} />
      <Link to={() => goToSchedule(m.project, m.record.id)}>{t(waits ? 'card.gate.answer' : 'card.gate.see')}</Link>
    </>
  )
}
