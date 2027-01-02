// The beginnings of many messages (R14): read in batches of the API's limit, 200 ids a read.
import { describe, expect, it, vi } from 'vitest'

const asked = vi.hoisted(() => [] as string[])
vi.mock('./client', async importOriginal => ({
  ...(await importOriginal<typeof import('./client')>()),
  http: () => ({
    get: async (url: string) => {
      const u = new URL(url, 'http://x')
      asked.push(url)
      return { items: u.searchParams.get('ids')!.split(',').map(id => ({ id, text: id, record: null })), records: { tasks: {}, findings: {}, todos: {}, rules: {}, schedules: {}, approvals: {} } }
    },
  }),
}))

import { BEGINNINGS_AT_MOST, beginnings } from './calls'

describe('beginnings (R14)', () => {
  it('reads_450_messages_in_batches_of_the_apis_limit', async () => {
    const ids = Array.from({ length: 450 }, (_, k) => `m${k}`)
    const got = await beginnings(ids)
    expect(BEGINNINGS_AT_MOST).toBe(200)
    const sizes = asked.map(u => new URL(u, 'http://x').searchParams.get('ids')!.split(',').length)
    expect(sizes).toEqual([200, 200, 50])
    expect(got.map(m => m.id)).toEqual(ids)
  })
})
