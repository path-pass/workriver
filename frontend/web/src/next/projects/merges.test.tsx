// A project's merges (page.md 6.1, R9): one read, each request named by what it carries (its
// intent's number and title, its repository's name); what an agent or a harness wrote is drawn
// as text (a direction control shown, not obeyed: security.md "Shown as text").
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { Live } from '../api/live'
import type { ProjectMerge } from '../api/wire'
import { LiveContext } from '../api/useLive'
import { Merges } from './Merges'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const RLO = '‮'
const svc = vi.hoisted(() => ({ reads: 0, items: [] as unknown[] }))
vi.mock('../api/calls', () => ({
  merges: async () => {
    svc.reads++
    return svc.items
  },
}))
vi.mock('../app/route', () => ({ go: () => {} }))

const request = (over: Partial<ProjectMerge>): ProjectMerge => ({
  id: 'r1', line: 'l1', intent: 'i1', repository: 'repo1', branch: `fix/${RLO}gnp.exe`, head_sha: 'abcdef0123456789', state: 'requested',
  result: { repository: 'repo1', request_sha: 'abcdef0123456789', outcome: { failed: { note: `conflict ${RLO}here` } } },
  shows: {
    implementations: [{ task: 't1', no: 3, kind: 'implement', asked: { harness: 'codex', model: `gpt ${RLO}x` }, ran_model: `ran ${RLO}y` }],
    reviews: [],
    findings: { open: 0, accepted: 0, rejected: 0, deferred: 0, unhandled: 0 },
  },
  intent_no: 7, intent_title: `ship ${RLO}it`, repository_name: 'app',
  ...over,
})

let root: Root, host: HTMLDivElement
beforeEach(() => {
  svc.reads = 0
  svc.items = [request({})]
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

const show = async () => {
  await act(async () => root.render(<LiveContext.Provider value={new Live({ hidden: () => false }, () => 0)}><Merges project="p" /></LiveContext.Provider>))
  await act(async () => {})
}

it('names each request by what it carries, in one read', async () => {
  await show()
  expect(svc.reads).toBe(1)
  const group = host.querySelector('[data-merge-group="i1"]')!
  expect(group.querySelector('h2')!.textContent).toContain('i7')
  expect(group.querySelector('[data-merge="r1"]')!.textContent).toContain('app')
  expect(group.querySelector('[data-ran="t1"]')!.textContent).toContain('i7#3')
})

it('says that nobody reviewed a commit only tests ran on, and lists the tests apart', async () => {
  const ran = (task: string, no: number, kind: 'review' | 'tests') => ({ task, no, kind, asked: null, ran_model: null })
  const rows = async (reviews: ReturnType<typeof ran>[]) => {
    svc.items = [request({ shows: { ...request({}).shows, reviews } })]
    act(() => root.unmount())
    root = createRoot(host)
    await show()
    return [...host.querySelectorAll('[data-merge="r1"] > div')].slice(2).map(d => [d.firstElementChild?.textContent, [...d.querySelectorAll('[data-ran]')].map(x => x.getAttribute('data-ran')), d.textContent!.includes('no review of this commit')])
  }
  const findings = [undefined, [], false]
  expect(await rows([ran('t4', 4, 'tests')])).toEqual([['review of this commit', [], true], ['tests run on this commit', ['t4'], false], findings])
  expect(await rows([ran('t4', 4, 'tests'), ran('t5', 5, 'review')])).toEqual([['review of this commit', ['t5'], false], ['tests run on this commit', ['t4'], false], findings])
  expect(await rows([ran('t5', 5, 'review')])).toEqual([['review of this commit', ['t5'], false], findings])
})

it('draws five requests of five intents from that one read', async () => {
  svc.items = [1, 2, 3, 4, 5].map(n => request({ id: `r${n}`, line: `l${n}`, intent: `i${n}`, intent_no: n, intent_title: `goal ${n}` }))
  await show()
  expect(svc.reads).toBe(1)
  expect([...host.querySelectorAll('[data-merge-group]')].map(g => g.getAttribute('data-merge-group'))).toEqual(['i1', 'i2', 'i3', 'i4', 'i5'])
  expect(host.querySelectorAll('[data-merge]')).toHaveLength(5)
  expect(host.querySelector('[data-merge-group="i4"] h2')!.textContent).toContain('i4')
})

it('draws the title, the branch, the note and the models as text, a direction control shown', async () => {
  await show()
  const t = host.textContent!
  for (const s of ['ship ⟨U+202E⟩it', 'fix/⟨U+202E⟩gnp.exe', 'conflict ⟨U+202E⟩here', 'gpt ⟨U+202E⟩x', 'ran ⟨U+202E⟩y']) expect(t).toContain(s)
  expect(t).not.toContain(RLO)
})
