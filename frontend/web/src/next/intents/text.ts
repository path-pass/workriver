import type en from '@/i18n/next/intents/en'
import { useText } from '@/i18n/next'

/** An intent's flow's texts (the `next.intents` namespace). */
export const useIntentText = () => useText<typeof en>('intents')
