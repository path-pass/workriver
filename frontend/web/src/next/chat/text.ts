import type en from '@/i18n/next/chat/en'
import { useText } from '@/i18n/next'

/** A conversation's texts (the `next.chat` namespace). */
export const useChatText = () => useText<typeof en>('chat')
