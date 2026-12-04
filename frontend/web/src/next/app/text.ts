import type en from '@/i18n/next/app/en'
import { useText } from '@/i18n/next'

/** The app's texts (the `next.app` namespace). */
export const useAppText = () => useText<typeof en>('app')
