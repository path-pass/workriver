import type en from '@/i18n/next/attention/en'
import { useText } from '@/i18n/next'

/** "Needs you"'s texts (the `next.attention` namespace). */
export const useAttentionText = () => useText<typeof en>('attention')
