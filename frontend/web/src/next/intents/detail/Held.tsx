// The answers that can still be taken back while another page is open (page.md 5.4): in the strip at
// the page's foot, each until it is sent.
import { useContext } from 'react'
import { visible } from '@/content/visible'
import { contentLang } from '@/i18n'
import { Stays } from '../../lib/Stays'
import { useIntentText } from '../text'
import { AnswersContext } from './answers'

/** `open`: the gate whose own form is on the screen, with its own "Undo". */
export function HeldAnswers({ open }: { open?: string }) {
  const { t } = useIntentText()
  const { sent, undo } = useContext(AnswersContext)!
  return (
    <Stays className="min-w-0">
      {/* Always there, so that each that comes is said, once. */}
      <div aria-live="polite" className="flex min-w-0 flex-col md:flex-row md:gap-5">
        {/* As high as the strip without its border: the first one makes it no higher. */}
        {Object.entries(sent).map(([task, s]) => s.delivery.step === 'pending' && task !== open && (
          <div key={task} className="flex h-[31px] min-w-0 items-center gap-3" data-held={task}>
            <span className="min-w-0 truncate" lang={contentLang(s.title)}>{visible(s.title)}</span>
            <span className="min-w-0 truncate text-ink">{visible([s.words, s.note].filter(Boolean).join(' · '))}</span>
            <button type="button" className="flex-none text-ink underline underline-offset-2" aria-label={`${t('deliver.undo')}: ${visible(s.title)}`} onClick={() => undo(task)}>{t('deliver.undo')}</button>
          </div>
        ))}
      </div>
    </Stays>
  )
}
