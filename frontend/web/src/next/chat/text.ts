import type en from '@/i18n/next/chat/en'
import { useText } from '@/i18n/next'
import type { FoundMerged } from '../api/wire'

/** A conversation's texts (the `next.chat` namespace). */
export const useChatText = () => useText<typeof en>('chat')

/** A merge found without the user's yes, in the page's language. */
export function useFoundMerged() {
  const { t } = useChatText()
  return (f: FoundMerged): string => t('card.found_merged', { ...f, commit: f.commit.slice(0, 8) })
}
