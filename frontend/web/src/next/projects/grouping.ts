// A project's merge requests as the page groups them (page.md 6.1): by intent, in the order the
// service gives them (its intents' rank, then the request's id), and within an intent its open
// requests (no result, not withdrawn) first, then as its team made them.
import { visible } from '@/content/visible'
import type { MergeRequest } from '../api/types'

export interface Group<R extends MergeRequest = MergeRequest> {
  intent: string
  requests: R[]
}

/** Whether a request is open: no result, and not withdrawn. */
export const isOpen = (r: MergeRequest) => r.result === null && r.state === 'requested'

/** The requests by intent, each intent where its first request is in the service's order. */
export function grouped<R extends MergeRequest>(list: R[]): Group<R>[] {
  const by = new Map<string, R[]>()
  for (const r of list) {
    const g = by.get(r.intent)
    if (g) g.push(r)
    else by.set(r.intent, [r])
  }
  // The service's order inside an intent is by id, as the team made them.
  return [...by].map(([intent, rs]) => ({ intent, requests: [...rs.filter(isOpen), ...rs.filter(r => !isOpen(r))] }))
}

/** A request's result as the `next.projects` dictionary's key and values. */
export function outcome(r: MergeRequest): { key: string; values: Record<string, string> } {
  const o = r.result?.outcome
  if (o && 'merged' in o) return { key: 'merges.merged', values: { sha: o.merged.sha, how: o.merged.how } }
  if (o) return o.failed.note ? { key: 'merges.failed', values: { note: visible(o.failed.note) } } : { key: 'merges.failedNoNote', values: {} }
  return r.state === 'withdrawn' ? { key: 'merges.withdrawn', values: {} } : { key: 'merges.open', values: {} }
}
