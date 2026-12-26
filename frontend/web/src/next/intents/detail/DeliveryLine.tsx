// The line that follows a gate's result to the agents: of the present page's work/Findings.tsx.
import { Button } from '@/ui/primitives/button'
import { useAct } from '@/work/actions'
import { useT } from '@/i18n'
import { MANAGER, type DeliveryStep } from '@/api/actions'
import type { Sent } from '@/conversations/types'
import { Who } from '@/agents/Mark'
import { CopyButton } from '@/ui/CopyButton'
import { Tip } from '@/ui/Tip'

/**
 * Where a message is: not gone yet (and can be taken back), delivered, picked up. Once the
 * service has it (`sent`), its record is shown, and its text is what gets copied.
 */
export function DeliveryLine({ id, sent, message }: { id: string; sent?: Sent; message?: boolean }) {
  const { t } = useT()
  const act = useAct()
  const local = act.delivery[id]
  const text = sent?.message ?? act.message[id]
  // The service's receipt, once there is one: over this page's attempt, even one it did not
  // take (another tab's result was recorded first).
  if (sent && (!local || local.step === 'recorded' || local.step === 'failed')) {
    const to = sent.to ?? ''
    const steps: [Sent['step'], string][] = sent.step === 'not-delivered'
      ? [['not-delivered', t('deliver.notDelivered', { reason: sent.reasonCode ? t(`deliver.reason.${sent.reasonCode}`) : t('deliver.reason.unknown') })]]
      : sent.step === 'held'
        ? [['held', t('deliver.held', { agent: to })]]
        : [
          ['delivered', sent.toManager ? t('deliver.toManager') : t('deliver.delivered', { agent: to })],
          ['picked', t('deliver.picked', { agent: to })],
        ]
    const at = steps.findIndex(([s]) => s === sent.step)
    return (
      <div className="mt-2 flex flex-wrap items-center gap-x-1.5 gap-y-1 text-xs" aria-live="polite">
        {steps.map(([s, label], k) => {
          const line = (
            <span key={s} className={k <= at ? (k === at ? 'font-semibold text-ink' : 'text-ink-2') : 'text-ink-2 opacity-50'}>
              {k > 0 && <span aria-hidden className="mr-1.5">→</span>}
              {s === 'picked' && k <= at && <Who name={to} />} {label}
            </span>
          )
          // The service's own words, for whoever needs the detail.
          return (s === 'not-delivered' || s === 'held') && sent.reason ? <Tip key={s} text={sent.reason}>{line}</Tip> : line
        })}
        {message && text && <CopyButton text={text} label={t('deliver.copy')} />}
      </div>
    )
  }
  const d = local
  if (!d) return null
  const manager = d.to === MANAGER
  const steps: [DeliveryStep, string][] = d.step === 'recorded' || d.step === 'failed'
    ? [['pending', t('deliver.pending')], [d.step, d.step === 'recorded' ? t('deliver.recorded') : t('deliver.failed')]]
    : [
        ['pending', t('deliver.pending')],
        ['delivered', manager ? t('deliver.toManager') : t('deliver.delivered', { agent: d.to })],
        ...(manager ? [] : [['picked', t('deliver.picked', { agent: d.to })] as [DeliveryStep, string]]),
      ]
  const at = steps.findIndex(([s]) => s === d.step)
  return (
    <div className="mt-2 flex flex-wrap items-center gap-x-1.5 gap-y-1 text-xs" aria-live="polite">
      {steps.map(([s, label], k) => (
        <span key={s} className={k <= at ? (k === at ? 'font-semibold text-ink' : 'text-ink-2') : 'text-ink-2 opacity-50'}>
          {k > 0 && <span aria-hidden className="mr-1.5">→</span>}
          {s === 'picked' && k <= at && <Who name={d.to} />} {label}
        </span>
      ))}
      {d.step === 'pending' && <Button variant="ghost" size="xs" className="rounded-sm" onClick={() => act.undo(id)}>{t('deliver.undo')}</Button>}
      {message && text && <CopyButton text={text} label={t('deliver.copy')} />}
    </div>
  )
}
