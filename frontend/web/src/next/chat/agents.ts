// The agents a conversation names (page.md 7.1): its authors, its recipients, the agents its
// texts refer to, and those the input box offers. The project's live agents (its manager, its
// teamleads, its workers at work) and, in an intent's channel, that intent's closed ones: each
// a whole list (services.md 4.3), read again on `agents`, on team changes (W13)
// and on `projects` (a machine cut off or back shows on its agents, the closed ones too). The page reads them once for
// the conversation it shows (`SharedAgents`, App.tsx): every view of that conversation's project
// and intent takes that one read (the agents view its closed ones), none reads them again.
import { createContext, useContext } from 'react'
import * as calls from '../api/calls'
import { together } from '../api/client'
import type { Agent } from '../api/wire'
import { useLive } from '../api/useLive'

export interface Agents {
  /** By id; undefined until a read answers: agents not read are not none. */
  byId: ReadonlyMap<string, Agent> | undefined
  /** The read failed, with nothing read before it to show. */
  error: unknown
  retry(): void
}

/**
 * Several lists as one, by id: of an agent in more than one, the later start says, and of one start
 * its close, for that comes after everything else; else the first list named.
 */
export function joined(...lists: Iterable<Agent>[]): Map<string, Agent> {
  const by = new Map<string, Agent>()
  for (const a of lists.flatMap(l => [...l])) {
    const has = by.get(a.id)
    if (!has || a.generation > has.generation || (a.generation === has.generation && a.state === 'closed')) by.set(a.id, a)
  }
  return by
}

/** One read of them, by id: two answers, between which one may have closed or started. */
export async function readAgents(project: string, intent?: string): Promise<ReadonlyMap<string, Agent>> {
  const [up, closed] = await together([calls.liveAgents(project), intent === undefined ? Promise.resolve([]) : calls.closedAgents(project, intent)])
  return joined(up, closed)
}

/** The one read of the conversation the page shows, with the project and intent it is of. */
export const SharedAgents = createContext<{ project: string; intent?: string; agents: Agents } | null>(null)

/** The agents of `project` (and of `intent`): the page's one read when it is of them, else a read of its own. */
export function useAgents(project: string, intent?: string): Agents {
  const shared = useContext(SharedAgents)
  const same = shared !== null && shared.project === project && shared.intent === intent
  const own = useAgentsRead(same ? null : { project, intent })
  return same ? shared.agents : own
}

/** A read of the agents of `of` (null: none). */
export function useAgentsRead(of: { project: string; intent?: string } | null): Agents {
  const live = useLive(of && `agents:${of.project}:${of.intent ?? ''}`, ['agents', 'work', 'projects'], () => readAgents(of!.project, of!.intent))
  return { byId: live.data, error: live.error, retry: live.retry }
}
