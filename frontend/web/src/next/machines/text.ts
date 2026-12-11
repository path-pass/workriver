import type en from '@/i18n/next/machines/en'
import { useText } from '@/i18n/next'

/** The machines' texts (the `next.machines` namespace). */
export const useMachinesText = () => useText<typeof en>('machines')
