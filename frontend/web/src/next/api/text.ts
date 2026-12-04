import type en from '@/i18n/next/api/en'
import { text, useText } from '@/i18n/next'

/** The API's texts (the `next.api` namespace): a refusal's words by its code. */
export const useApiText = () => useText<typeof en>('api')
export const apiText = (key: Parameters<typeof text<typeof en>>[1], values?: Record<string, string | number>) => text<typeof en>('api', key, values)
