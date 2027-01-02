import type en from '@/i18n/next/chat/en'
import { visible } from '@/content/visible'
import { useText } from '@/i18n/next'
import type { FoundMerged, Role } from '../api/wire'

/** A conversation's texts (the `next.chat` namespace). */
export const useChatText = () => useText<typeof en>('chat')

/** An agent's name where the page speaks of it. A worker's is any word, so its role stands beside it. */
export function useCalled() {
  const { t } = useChatText()
  return (name: string, role: Role) => (role === 'worker' ? `${visible(name)} ${t('role.worker')}` : visible(name))
}

/** A merge found without the user's yes, in the page's language. */
export function useFoundMerged() {
  const { t } = useChatText()
  return (f: FoundMerged): string => t('card.found_merged', { ...f, commit: f.commit.slice(0, 8) })
}
