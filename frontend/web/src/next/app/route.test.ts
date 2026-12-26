// Going to a task (route.ts): its panel and its thread; a thread that is there already stays, not
// read again (page.md 5.1a).
import { beforeEach, expect, it, vi } from 'vitest'
import { go, goToTask } from './route'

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
