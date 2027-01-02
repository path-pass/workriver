// The line that follows a gate's answer until the service's record of it is read: of the present
// page's work/Findings.tsx.
import { useContext } from 'react'
import { Button } from '@/ui/primitives/button'
import { CopyButton } from '@/ui/CopyButton'
import { FailedRead } from '../../app/frames'
import { useIntentText } from '../text'
import { AnswersContext } from './answers'

/** Where an answer is: not gone yet (and can be taken back), on its way, with the service, not known, or not recorded. `message`: what of it can be copied. */
export function DeliveryLine({ id, message }: { id: string; message?: string }) {
  const { t } = useIntentText()
  const { sent, undo, recheck } = useContext(AnswersContext)!
  const local = sent[id]
  if (!local || local.delivery.step === 'over') return null
  const d = local.delivery
  const unread = d.step === 'unknown' && d.error !== undefined
  const first = unread ? 'unread' : d.step === 'sending' || d.step === 'unknown' ? d.step : 'pending'
  const steps = [[first, t(`deliver.${first}`)], d.step === 'failed' ? ['failed', t(d.error === undefined ? 'deliver.lost' : 'deliver.failed')] : ['recorded', t('deliver.recorded')]] as const
  const at = d.step === 'recorded' || d.step === 'failed' ? 1 : 0
  return (
    <div className="mt-2 flex flex-wrap items-center gap-x-1.5 gap-y-1 text-xs" aria-live="polite" data-sent={d.step}>
      {steps.map(([s, label], k) => (
        <span key={s} className={k <= at ? (k === at ? 'font-semibold text-ink' : 'text-ink-2') : 'text-ink-2 opacity-50'}>
          {k > 0 && <span aria-hidden className="mr-1.5">→</span>}
          {label}
        </span>
      ))}
      {d.step === 'pending' && <Button variant="ghost" size="xs" className="rounded-sm" onClick={() => undo(id)}>{t('deliver.undo')}</Button>}
      {message && <CopyButton text={message} label={t('deliver.copy')} />}
      {unread && <div className="w-full"><FailedRead error={d.error} retry={() => recheck(id)} /></div>}
    </div>
  )
}
