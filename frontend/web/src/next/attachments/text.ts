import type en from '@/i18n/next/attachments/en'
import { useText } from '@/i18n/next'

/** A message's files' texts (the `next.attachments` namespace). */
export const useFilesText = () => useText<typeof en>('attachments')
