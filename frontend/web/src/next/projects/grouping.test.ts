import { describe, expect, it } from 'vitest'
import type { MergeRequest } from '../api/types'
import { grouped, outcome } from './grouping'

const req = (id: string, intent: string, over: Partial<MergeRequest> = {}): MergeRequest => ({
  id, line: 'l', intent, repository: 'r', branch: 'b', head_sha: 'abcdef1234', machine: 'm', state: 'requested', result: null,
  shows: { implementations: [], reviews: [], findings: { open: 0, accepted: 0, rejected: 0, deferred: 0, unhandled: 0 } }, ...over,
})
const merged = { machine: 'm', repository: 'r', request_sha: 'x', outcome: { merged: { sha: 'feed', how: 'fast_forward' as const } } }

describe("a project's merge requests (page.md 6.1)", () => {
  it('are grouped by intent in the order the service gives the intents, open ones first inside a group, then as made', () => {
    // The service's order: by the intent's rank, then the request's id; two intents of one rank interleave.
    const list = [req('1', 'x', { result: merged }), req('2', 'y'), req('3', 'x'), req('4', 'x', { state: 'withdrawn' }), req('5', 'y', { result: merged })]
    expect(grouped(list).map(g => [g.intent, g.requests.map(r => r.id)])).toEqual([
      ['x', ['3', '1', '4']],
      ['y', ['2', '5']],
    ])
  })

  it("say their result: merged with how, failed with its note, withdrawn, or none yet", () => {
    expect(outcome(req('1', 'x', { result: merged }))).toEqual({ key: 'merges.merged', values: { sha: 'feed', how: 'fast_forward' } })
    expect(outcome(req('1', 'x', { result: { ...merged, outcome: { failed: { note: 'the tests fail' } } } }))).toEqual({ key: 'merges.failed', values: { note: 'the tests fail' } })
    expect(outcome(req('1', 'x', { result: { ...merged, outcome: { failed: { note: null } } } }))).toEqual({ key: 'merges.failedNoNote', values: {} })
    expect(outcome(req('1', 'x', { state: 'withdrawn' }))).toEqual({ key: 'merges.withdrawn', values: {} })
    expect(outcome(req('1', 'x'))).toEqual({ key: 'merges.open', values: {} })
  })
})
