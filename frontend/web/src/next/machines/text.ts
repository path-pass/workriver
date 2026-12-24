import type en from '@/i18n/next/machines/en'
import { useText } from '@/i18n/next'
import { shortTime } from '../agents/line'
import type { Machine } from '../api/wire'

/** The machines' texts (the `next.machines` namespace). */
export const useMachinesText = () => useText<typeof en>('machines')

/** Since when a machine has been cut off, in words; null while it is not. */
export function useCutOff() {
  const { t, lang } = useMachinesText()
  return (m: Machine | undefined): string | null => {
    if (!m || m.state === 'removed' || m.connected || !m.ever_connected) return null
    return m.heard_at_ms === null ? t('down') : t('cut', { time: shortTime(m.heard_at_ms, lang) })
  }
}
