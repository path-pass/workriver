// Going to a task (route.ts): its panel and its thread; a thread that is there already stays, not
// read again (page.md 5.1a). Going to a message: what the middle shows stays where it is the
// message's own project or intent (7.2).
import { beforeEach, expect, it, vi } from 'vitest'
import type { Message } from '../api/messages'
import { go, goToAnswer, goToMessage, goToTask, goToView } from './route'

const at = (url: string) => window.history.replaceState(null, '', url)
const now = () => window.location.pathname + window.location.search + window.location.hash
const T = { id: 't1', intent: 'i1', root: 'm1' }
beforeEach(() => at('/'))

it.each([
  ['from the channel, its panel and its thread', '/p/p1/i/i1?view=code#m-m9', '/p/p1/i/i1?task=t1'],
  ["from another task's thread", '/p/p1/i/i1?task=t2#m-m9', '/p/p1/i/i1?task=t1'],
  ['from another intent', '/p/p2/i/i2?task=t1', '/p/p1/i/i1?task=t1'],
  ['its own thread stays, with the message it is at', '/p/p1/i/i1?task=t1#m-m2', '/p/p1/i/i1?task=t1#m-m2'],
  ['its thread opened from the channel stays that thread', '/p/p1/i/i1?thread=m1#m-m2', '/p/p1/i/i1?task=t1&thread=m1&talk=channel#m-m2'],
  ['and with another task picked beside it', '/p/p1/i/i1?task=t2&thread=m1&talk=channel', '/p/p1/i/i1?task=t1&thread=m1&talk=channel'],
  ['with the channel in its place, its thread', '/p/p1/i/i1?task=t1&talk=channel', '/p/p1/i/i1?task=t1'],
])('%s', (_, from, to) => {
  at(from)
  goToTask('p1', T)
  expect(now()).toBe(to)
})

const I = { kind: 'intent', project: 'p1', intent: 'i1' } as const
it.each([
  ["its thread", ''],
  ['the channel', '&talk=channel#m-m2'],
  ['a thread of the channel', '&thread=m7&talk=channel'],
  ['"needs you"', '&right=needs'],
])('a task is picked, and %s is on the right: another view changes the middle alone, and back at the flow the task is picked with its finding', (_, right) => {
  const on = (view: string) => `/p/p1/i/i1?view=${view}&task=t1&finding=f1${right}`
  const [query, anchor = ''] = right.split('#')
  at(`/p/p1/i/i1?task=t1&finding=f1${right}`)
  goToView({ ...I, view: 'code' })
  expect(now()).toBe(on('code'))
  goToView({ ...I, view: 'code', line: 'l1', commit: '0123' })
  expect(now(), "a merge's commit").toBe(`/p/p1/i/i1?view=code&task=t1&finding=f1&line=l1&commit=0123${query}${anchor && `#${anchor}`}`)
  goToView({ ...I, view: 'agents', agent: 'a1' })
  expect(now(), "an agent's reference").toBe(`/p/p1/i/i1?view=agents&task=t1&finding=f1&agent=a1${query}${anchor && `#${anchor}`}`)
  goToView({ ...I, view: 'agents' })
  expect(now()).toBe(on('agents'))
  goToView({ ...I, view: 'flow' })
  expect(now()).toBe(on('flow'))
})

it.each([
  ["from a gate's page, which keeps its thread", '/p/p1/i/i1?view=answer&task=t1#m-m9', '/p/p1/i/i1?view=code&task=t1&line=l1&commit=0123#m-m9'],
  ['from the page of a question, with its thread', '/p/p1/i/i1?view=answer&message=m9&thread=m5#m-m9', '/p/p1/i/i1?view=code&line=l1&commit=0123&thread=m5#m-m9'],
  ['with nothing picked', '/p/p1/i/i1?thread=m5', '/p/p1/i/i1?view=code&line=l1&commit=0123&thread=m5'],
  ['a commit of no task is picked no more', '/p/p1/i/i1?commit=4567', '/p/p1/i/i1?view=code&line=l1&commit=0123'],
  ['from another intent, its own place', '/p/p1/i/i2?task=t2&thread=m5&talk=channel', '/p/p1/i/i1?view=code&line=l1&commit=0123'],
  ['from a project', '/p/p1?thread=m5', '/p/p1/i/i1?view=code&line=l1&commit=0123'],
])('to a commit in the code, %s', (_, from, to) => {
  at(from)
  goToView({ ...I, view: 'code', line: 'l1', commit: '0123' })
  expect(now()).toBe(to)
})

it.each([
  ['from the channel', '/p/p1/i/i1', '/p/p1/i/i1?task=t1&finding=f1'],
  ['its own thread stays, with the message it is at', '/p/p1/i/i1?task=t1&finding=f2#m-m2', '/p/p1/i/i1?task=t1&finding=f1#m-m2'],
  ['its thread opened from the channel stays that thread', '/p/p1/i/i1?thread=m1#m-m2', '/p/p1/i/i1?task=t1&finding=f1&thread=m1&talk=channel#m-m2'],
])('to a finding of it, %s', (_, from, to) => {
  at(from)
  goToTask('p1', { ...T, finding: 'f1' })
  expect(now()).toBe(to)
})

it('makes a new entry for another task, none for another finding of the same one, and nothing for the same address', () => {
  at('/p/p1/i/i1')
  const push = vi.spyOn(window.history, 'pushState'), replace = vi.spyOn(window.history, 'replaceState')
  const did = (act: () => void) => {
    push.mockClear()
    replace.mockClear()
    act()
    return [push.mock.calls.length, replace.mock.calls.length]
  }
  const to = (finding?: string, id = 't1') => () => goToTask('p1', { ...T, id, finding })
  expect(did(to('f1')), 'its panel, from the channel').toEqual([1, 0])
  expect(did(to('f2')), 'another finding of it').toEqual([0, 1])
  expect(did(to('f2')), 'the same again').toEqual([0, 0])
  expect(did(to()), 'none of them').toEqual([0, 1])
  expect(did(to()), 'the task again').toEqual([0, 0])
  expect(did(to('f3', 't2')), 'of another task').toEqual([1, 0])
  expect(did(() => go({ kind: 'intent', project: 'p1', intent: 'i1', view: 'code' })), 'another view').toEqual([1, 0])
  at('/p/p1/i/i1?view=flow&task=t1&finding=f1')
  expect(did(to('f2')), 'another finding, from the flow named in the address').toEqual([0, 1])
  at('/p/p1/i/i1?view=code&task=t1&finding=f1')
  expect(did(to('f2')), 'from another view').toEqual([1, 0])
  at('/p/p1/i/i1?view=flow&task=t1&talk=channel&finding=f1')
  expect(did(to('f2')), 'from another conversation').toEqual([1, 0])
  vi.restoreAllMocks()
})

it('to the task alone, no finding of it stays named', () => {
  at('/p/p1/i/i1?task=t1&finding=f1#m-m2')
  goToTask('p1', T)
  expect(now()).toBe('/p/p1/i/i1?task=t1#m-m2')
})

const said = (channel: { kind: 'project' } | { kind: 'intent'; id: string }, root: string | null) => ({ id: 'm9', project: 'p1', place: { channel, root } }) as unknown as Message
const I1 = { kind: 'intent', id: 'i1' } as const, P1 = { kind: 'project' } as const
it.each([
  ['the merges of its project stay', '/p/p1?view=merges&right=needs', P1, null, undefined, '/p/p1?view=merges#m-m9'],
  ['its manager stays, and the thread is its own', '/p/p1?view=manager&thread=m1#m-m2', P1, 'm5', undefined, '/p/p1?view=manager&thread=m5#m-m9'],
  ['a thread that was there gives way to the channel', '/p/p1?view=manager&thread=m1', P1, null, undefined, '/p/p1?view=manager#m-m9'],
  ['an agent open in its intent stays', '/p/p1/i/i1?view=agents&agent=a1&right=needs', I1, 'm5', undefined, '/p/p1/i/i1?view=agents&agent=a1&thread=m5#m-m9'],
  ['the code stays, also for a request of a task', '/p/p1/i/i1?view=code&right=needs', I1, 'm5', 't1', '/p/p1/i/i1?view=code&thread=m5#m-m9'],
  ['the panel of another task stays, with its finding', '/p/p1/i/i1?task=t2&finding=f1&right=needs', I1, 'm5', 't1', '/p/p1/i/i1?task=t2&finding=f1&thread=m5&talk=channel#m-m9'],
  ['the panel stays beside a message of the channel', '/p/p1/i/i1?task=t2', I1, null, undefined, '/p/p1/i/i1?task=t2&talk=channel#m-m9'],
  ["a request of the task whose panel is open is in that task's thread", '/p/p1/i/i1?task=t1&thread=m7&talk=channel&right=needs', I1, 'm5', 't1', '/p/p1/i/i1?task=t1#m-m9'],
  ['a commit picked stays', '/p/p1/i/i1?commit=abc', I1, 'm5', 't1', '/p/p1/i/i1?commit=abc&thread=m5#m-m9'],
  ['from another intent, its own', '/p/p1/i/i2?view=code&right=needs', I1, 'm5', undefined, '/p/p1/i/i1?thread=m5#m-m9'],
  ["from another intent, its task's panel", '/p/p1/i/i2?task=t2&right=needs', I1, 'm5', 't1', '/p/p1/i/i1?task=t1#m-m9'],
  ["from an intent to the project's channel", '/p/p1/i/i1?view=code', P1, null, undefined, '/p/p1#m-m9'],
  ['from another project', '/p/p2?view=manager', P1, null, undefined, '/p/p1#m-m9'],
  ['from the machines', '/machines?right=needs', I1, null, undefined, '/p/p1/i/i1#m-m9'],
])('to a message: %s', (_, from, channel, root, own, to) => {
  at(from)
  goToMessage(said(channel, root), own)
  expect(now()).toBe(to)
})

it('to a message, back is what was there', () => {
  at('/p/p1/i/i1?view=code&right=needs')
  const push = vi.spyOn(window.history, 'pushState')
  goToMessage(said(I1, 'm5'))
  expect(push).toHaveBeenCalledTimes(1)
  vi.restoreAllMocks()
})

const G = { project: 'p1', intent: 'i1', task: 't1', card: 'm9' }, M = { project: 'p1', intent: 'i1', card: 'm9', thread: 'm5' }
it.each([
  ['a gate, with its card in its own thread', '/p/p2?view=manager&thread=m1', G, undefined, '/p/p1/i/i1?view=answer&task=t1#m-m9'],
  ['from the list, which stays', '/p/p1/i/i1?view=code&right=needs', G, 'needs', '/p/p1/i/i1?view=answer&task=t1&right=needs#m-m9'],
  ['a message, with its thread', '/p/p1/i/i1?task=t2&talk=channel', M, undefined, '/p/p1/i/i1?view=answer&message=m9&thread=m5#m-m9'],
  ["one of a project's channel", '/machines', { project: 'p1', card: 'm9' }, undefined, '/p/p1?view=answer&message=m9#m-m9'],
] as const)('to the page of %s', (_, from, of, right, to) => {
  at(from)
  goToAnswer(of, { right })
  expect(now()).toBe(to)
})

it('the page of one thing stays while its conversation goes elsewhere, and a chip of its gate leads to the flow', () => {
  at('/p/p1/i/i1?view=answer&message=m9&thread=m5#m-m9')
  goToMessage(said(I1, null))
  expect(now()).toBe('/p/p1/i/i1?view=answer&message=m9#m-m9')
  goToMessage({ ...said(I1, 'm7'), id: 'm8' })
  expect(now()).toBe('/p/p1/i/i1?view=answer&message=m9&thread=m7#m-m8')
  at('/p/p1/i/i1?view=answer&task=t1#m-m9')
  goToTask('p1', T)
  expect(now()).toBe('/p/p1/i/i1?task=t1#m-m9')
})

it('an address put right is no new entry', () => {
  at('/p/p2/i/i2?view=answer&message=m9')
  const push = vi.spyOn(window.history, 'pushState')
  goToAnswer(M, { replace: true })
  expect([now(), push.mock.calls.length]).toEqual(['/p/p1/i/i1?view=answer&message=m9&thread=m5#m-m9', 0])
  vi.restoreAllMocks()
})
