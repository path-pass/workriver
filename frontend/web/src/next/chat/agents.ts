// The agents a conversation names (page.md 7.1): its authors, its recipients, the agents its
// texts refer to, and those the input box offers. The project's live agents (its manager, its
// teamleads, its workers at work) and, in an intent's channel, that intent's closed ones: each
// a whole list (services.md 4.3), read again on an `agents` notice.
import * as calls from '../api/calls'
import type { Agent } from '../api/types'
import { useLive } from '../api/useLive'

export interface Agents {
  /** By id; undefined until a read answers: agents not read are not none. */
  byId: ReadonlyMap<string, Agent> | undefined
  /** The read failed, with nothing read before it to show. */
  error: unknown
  retry(): void
}

/** One read of them, by id. */
export async function readAgents(project: string, intent?: string): Promise<ReadonlyMap<string, Agent>> {
  const [up, closed] = await Promise.all([calls.liveAgents(project), intent === undefined ? Promise.resolve([]) : calls.closedAgents(project, intent)])
  return new Map([...closed, ...up].map(a => [a.id, a]))
}

export function useAgents(project: string, intent?: string): Agents {
  const live = useLive(`agents:${project}:${intent ?? ''}`, ['agents'], () => readAgents(project, intent))
  return { byId: live.data, error: live.error, retry: live.retry }
}
