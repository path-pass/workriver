// The calls whose route always sends a field the answer's type leaves optional (it serves other
// callers or another form of the route too): missing, the answer is the service's fault and is
// refused as Broken, never filled in; a write that was not read back stays what it is.
import { beforeEach, describe, expect, it, vi } from 'vitest'

const answer = vi.hoisted(() => ({ get: undefined as unknown, post: undefined as unknown }))
vi.mock('./client', async real => ({
  ...(await real<typeof import('./client')>()),
  http: () => ({ get: async () => answer.get, post: async () => answer.post }),
}))

const { Broken } = await import('./client')
const calls = await import('./calls')

beforeEach(() => {
  answer.get = undefined
  answer.post = undefined
})

describe('a field its route always sends (P3-2)', () => {
  it('cannot offer incomplete joining data', async () => {
    answer.get = { items: [], this: 'm' }
    await expect(calls.machines()).rejects.toEqual(new Broken('socket'))
  })

  it("a machine read as the user without its sign-ins is refused, never read as none", async () => {
    answer.get = { items: [{ id: 'm', name: 'm', state: 'active', harnesses: [] }], this: 'm', socket: '/case/api.sock' }
    await expect(calls.machines()).rejects.toEqual(new Broken('sign_in'))
    answer.get = { items: [{ id: 'm', name: 'm', state: 'active', harnesses: [], sign_in: [] }], this: 'm', socket: '/case/api.sock' }
    expect((await calls.machines()).items[0]!.sign_in).toEqual([])
  })

  it('the open to-dos without the count of archived ones are refused, never read as 0', async () => {
    answer.get = { items: [] }
    await expect(calls.todos('p')).rejects.toEqual(new Broken('archived'))
    answer.get = { items: [], archived: 0 }
    expect((await calls.todos('p')).archived).toBe(0)
  })

  it("a to-do's start read back without its draft is refused; one not read back stays as it is", async () => {
    answer.post = { todo: { id: 't' } }
    await expect(calls.startTodo('t')).rejects.toEqual(new Broken('intent'))
    const notRead = { written: { intent: 'i1' }, not_read: { refused: { kind: 'broken', code: 'x', params: {}, message: 'm' } } }
    answer.post = notRead
    expect(await calls.startTodo('t')).toEqual(notRead)
  })
})
