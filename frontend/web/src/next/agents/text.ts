import type en from '@/i18n/next/agents/en'
import { useText } from '@/i18n/next'

/** An intent's agents' texts (the `next.agents` namespace). */
export const useAgentsText = () => useText<typeof en>('agents')

/**
 * How long since `since` (milliseconds) in the page's minutes (the manager's decision D):
 * "less than a minute" under one, else the largest whole unit.
 */
export function useSince() {
  const { t, waited } = useAgentsText()
  return (since: number) => (Date.now() - since < 60_000 ? t('lessThanMinute') : waited(since))
}
