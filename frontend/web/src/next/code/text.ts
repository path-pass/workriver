import type en from '@/i18n/next/code/en'
import { useText } from '@/i18n/next'

/** The code view's texts (the `next.code` namespace). */
export const useCodeText = () => useText<typeof en>('code')
