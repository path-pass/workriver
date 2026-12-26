// The line that follows a gate's answer until the service's record of it is read: of the present
// page's work/Findings.tsx.
import { useContext } from 'react'
import { Button } from '@/ui/primitives/button'
import { CopyButton } from '@/ui/CopyButton'
import { useIntentText } from '../text'
import { AnswersContext, gateMessage } from './answers'

/** Where an answer is: not gone yet (and can be taken back), with the service, or not taken by it. */
export function DeliveryLine({ id, message }: { id: string; message?: boolean }) {
  const { t } = useIntentText()
  const { sent, undo } = useContext(AnswersContext)!
  const local = sent[id]
  if (!local) return null
  const d = local.delivery
  const steps = [['pending', t('deliver.pending')], d.step === 'failed' ? ['failed', t('deliver.failed')] : ['recorded', t('deliver.recorded')]] as const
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
      {message && <CopyButton text={gateMessage(local)} label={t('deliver.copy')} />}
    </div>
  )
}
