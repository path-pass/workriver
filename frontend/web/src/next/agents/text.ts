import type en from '@/i18n/next/agents/en'
import { useText } from '@/i18n/next'

/** An intent's agents' texts (the `next.agents` namespace). */
export const useAgentsText = () => useText<typeof en>('agents')
