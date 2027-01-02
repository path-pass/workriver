// The records of a list of messages (page.md 21.2): each is sent once, beside them, and every
// call that reads messages gives each message what its card draws.
import { beforeEach, describe, expect, it, vi } from 'vitest'

const answer = vi.hoisted(() => ({ body: undefined as unknown }))
vi.mock('./client', async real => {
  const read = async () => answer.body
  return { ...(await real<typeof import('./client')>()), http: () => ({ get: read, post: read, postForm: read }) }
})
const calls = await import('./calls')
const { post } = await import('./conversation')
const { shown } = await import('./messages')
type Wire = import('./wire').Message
type Records = import('./wire').Records

const none = { tasks: {}, findings: {}, todos: {}, rules: {}, schedules: {}, approvals: {} }
const records = { ...none, tasks: { t1: { id: 't1', title: 'one' } } } as unknown as Records
const list = [{ id: 'm1', record: { kind: 'delivered', id: 't1' } }, { id: 'm2', record: { kind: 'task_noted', id: 't1' } }, { id: 'm3', record: null }] as unknown as Wire[]
const c = { channel: 'intent', id: 'i1' } as Parameters<typeof calls.chat>[0]
const sent = (files: File[]) => post({ to: c, text: 'x', draft: 'd', files })

beforeEach(() => { answer.body = undefined })

describe('the records of messages', () => {
  // Each call that reads a list, with where the list is in the service's answer and in what the call gives.
  it.each([
    ['chat', { messages: list, records, names: {} }, async () => (await calls.chat(c)).messages],
    ['unread', { items: list, records, names: {} }, async () => (await calls.unread(c)).items],
    ['unreadAll', { items: list, records, names: {} }, async () => (await calls.unreadAll()).items],
    ['needs', { gates: [], messages: { items: list, records, names: {} } }, async () => (await calls.needs()).messages.items],
    ['beginnings', { items: list, records }, () => calls.beginnings(['m1', 'm2', 'm3'])],
  ])('%s: one object for all that name it', async (_, body, read) => {
    answer.body = body
    const got = await read()
    expect(got.map(m => m.record?.task?.title)).toEqual(['one', 'one', undefined])
    expect(got[0]!.record!.task).toBe(got[1]!.record!.task)
    expect(got[2]!.record).toBeNull()
  })

  it.each([
    ['message', () => calls.message('m1')],
    ['takeBack', () => calls.takeBack('m1')],
    ['post', () => sent([])],
    ['post with a file', () => sent([new File(['x'], 'a')])],
  ])('%s: the one message with its own', async (_, read) => {
    answer.body = { message: list[0], records, names: { n: 1 } }
    expect(await read()).toEqual({ message: { id: 'm1', record: { kind: 'delivered', id: 't1', task: { id: 't1', title: 'one' } } }, names: { n: 1 } })
  })

  it('a message written and not read back stays what it is', async () => {
    answer.body = { written: { message: 'm1' }, not_read: { refused: { kind: 'broken', code: 'x', params: {}, message: 'm' } } }
    expect(await calls.takeBack('m1')).toEqual(answer.body)
  })

  it('each kind takes from its own table; one the reader may not read has none', () => {
    const all = Object.fromEntries(Object.keys(none).map(table => [table, { x: { id: 'x', table } }])) as unknown as Records
    const wanted = {
      task: ['task', 'assigned', 'delivered', 'gate', 'gate_answered', 'task_noted', 'task_dropped', 'task_held'],
      finding: ['finding', 'finding_noted', 'finding_decided'],
      todo: ['todo'],
      schedule: ['schedule_suggestion'],
      approval: ['approval'],
    }
    const of = (kind: string, from: Records) => shown([{ id: 'm', record: { kind, id: 'x' } } as Wire], from)[0]!.record as unknown as Record<string, unknown>
    for (const [part, kinds] of Object.entries(wanted))
      for (const kind of kinds) {
        expect(of(kind, all), kind).toEqual({ kind, id: 'x', [part]: { id: 'x', table: `${part}s` } })
        expect(of(kind, none)[part], kind).toBeUndefined()
      }
    expect(of('notice', all)).toEqual({ kind: 'notice', id: 'x' })
  })
})
