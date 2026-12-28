import type en from '@/i18n/next/agents/en'
import { useText } from '@/i18n/next'
import type { AgentNotice, Cause } from '../api/wire'

/** An intent's agents' texts (the `next.agents` namespace). */
export const useAgentsText = () => useText<typeof en>('agents')

/** Why an agent stopped or did not start, in the page's language; a `text` as it was recorded. */
export function useCause() {
  const { t } = useAgentsText()
  return (c: Cause): string => (c.kind === 'text' ? c.text : t(`cause.${c.kind}`, c))
}

/** workriver's notice of an agent in the page's language; `name`: how an id is written, itself where the text's ids are drawn as chips. */
export function useNotice() {
  const { t } = useAgentsText()
  const cause = useCause()
  return ({ agent, event: e, answers = [] }: AgentNotice, name: (id: string) => string = id => id): string => {
    const values = e && { ...e, agent: name(agent), why: e.kind === 'stopped' ? cause(e.why) : '', left: e.kind === 'closed' ? e.left.join(', ') : '' }
    const said = e && t(e.kind === 'closed' && e.left.length > 0 ? 'notice.closed_left' : `notice.${e.kind}`, values)
    return [said, ...answers.map(a => t('notice.answer', { gate: name(a.gate), task: name(a.task) }))].filter(s => s).join(' ')
  }
}

/**
 * How long since `since` (milliseconds) in the page's minutes (the manager's decision D):
 * "less than a minute" under one, else the largest whole unit.
 */
export function useSince() {
  const { t, waited } = useAgentsText()
  return (since: number) => (Date.now() - since < 60_000 ? t('lessThanMinute') : waited(since))
}
