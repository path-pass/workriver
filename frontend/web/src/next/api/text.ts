import type en from '@/i18n/next/api/en'
import { hasText, text, useText } from '@/i18n/next'
import type { Older, Refused } from './wire'

/** The API's texts (the `next.api` namespace): a refusal's words by its code. */
export const useApiText = () => useText<typeof en>('api')

/** A reason shown both at a refused write and while work is paused. */
export function reasonText(reason: Older | Refused): string {
  const key = `codes.${reason.code.replace(/\./g, '_')}`
  if ('message' in reason && !hasText('api', key)) return reason.message
  return text<typeof en>('api', key as never, reason.params)
}
