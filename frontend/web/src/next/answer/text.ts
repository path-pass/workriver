// The words of the page of one thing (src/i18n/next/answer/).
import { useText } from '@/i18n/next'
import type en from '@/i18n/next/answer/en'

export const useAnswerText = () => useText<typeof en>('answer')
