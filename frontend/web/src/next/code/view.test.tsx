// The code view (page.md 5.2), fed the route's own answers (__fixtures__/diff.ts: route.json is
// what crates/workriver/tests/entry.rs reads through the route): the line picker, the commit
// picker, every kind of change drawn, pages read when needed, "read again", a refusal in place.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { VirtuosoMockContext } from 'react-virtuoso'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { Refused } from '../api/client'
import { Live } from '../api/live'
import type { IntentParts, LineDiff, Line } from '../api/types'
import { LiveContext } from '../api/useLive'
import { C1, FIRST, ONE, SECOND, WHOLE } from './__fixtures__/diff'
import { CodeView } from './View'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const svc = vi.hoisted(() => ({
  reads: [] as { line: string; commit?: string; after?: string }[],
  answer: (_: { line: string; commit?: string; after?: string }): Promise<unknown> => Promise.resolve(undefined),
}))
vi.mock('../api/calls', () => ({
  lineDiff: (line: string, way: { commit?: string; after?: string } = {}) => {
    const asked = { line, ...way }
    svc.reads.push(asked)
    return svc.answer(asked)
  },
  project: async () => ({ project: { id: 'p' }, repositories: [{ id: 'r1', name: 'app' }] }),
}))

const line = (id: string, more: Partial<Line>): Line => ({ id, intent: 'i', no: 1, title: id, repository: 'r1', branch: `feat/${id}`, state: 'open', handoff: null, ...more })
const LINES = [line('l0', { repository: null, branch: null }), line('l1', { state: 'closed' }), line('l2', {}), line('l3', { state: 'dropped' })]
const parts = (lines: Line[]): IntentParts => ({ intent: { id: 'i', no: 14 } as IntentParts['intent'], lines })

/** Each read answered from `pages`: the first page, a page read on, one commit's. */
const answering = (pages: { first: LineDiff; second?: LineDiff; commit?: LineDiff }) => (a: { commit?: string; after?: string }) =>
  Promise.resolve(a.commit ? pages.commit : a.after ? pages.second : pages.first)

let root: Root, host: HTMLDivElement
beforeEach(() => {
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  svc.reads = []
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

const live = new Live({ hidden: () => false }, () => 0)
/** The view, its list drawing `rows` rows at a time. */
const show = (lines: Line[], rows = 200) =>
  act(async () =>
    root.render(
      <LiveContext.Provider value={live}>
        <VirtuosoMockContext.Provider value={{ viewportHeight: rows * 20, itemHeight: 20 }}>
          <CodeView address={{ kind: 'intent', project: 'p', intent: 'i', view: 'code' }} parts={parts(lines)} />
        </VirtuosoMockContext.Provider>
      </LiveContext.Provider>,
    ),
  )
const settle = () => act(async () => new Promise(r => setTimeout(r, 0)))
const $ = <T extends Element = HTMLElement>(s: string) => host.querySelector<T>(s)
const $$ = (s: string) => [...host.querySelectorAll<HTMLElement>(s)]
const choose = (select: HTMLSelectElement, value: string) =>
  act(async () => {
    select.value = value
    select.dispatchEvent(new Event('change', { bubbles: true }))
  })

describe('the lines of an intent', () => {
  it('none that names a repository: says so, and reads nothing', async () => {
    await show([LINES[0]!])
    expect($('[data-no-code]')!.textContent).toBe('No line of this intent produces code.')
    expect(svc.reads).toEqual([])
  })

  it('the picker lists the lines with code, by branch and repository, an ended one in words; the first open one is read, once', async () => {
    svc.answer = answering({ first: WHOLE })
    await show(LINES)
    await settle()
    const options = [...$<HTMLSelectElement>('[data-line-picker]')!.options].map(o => [o.value, o.textContent])
    expect(options).toEqual([
      ['l1', 'feat/l1 · app (closed)'],
      ['l2', 'feat/l2 · app'],
      ['l3', 'feat/l3 · app (dropped)'],
    ])
    expect($<HTMLSelectElement>('[data-line-picker]')!.value).toBe('l2')
    expect(svc.reads).toEqual([{ line: 'l2' }])
    await choose($<HTMLSelectElement>('[data-line-picker]')!, 'l1')
    await settle()
    expect(svc.reads.at(-1)).toEqual({ line: 'l1' })
  })
})

describe('a reading', () => {
  it('every kind of change the route gives is drawn: heads with their states and counts, modes, notes, lines with both numbers', async () => {
    svc.answer = answering({ first: WHOLE })
    await show(LINES)
    await settle()
    const heads = $$('[data-diff-file]').map(h => h.getAttribute('data-diff-file'))
    expect(heads).toEqual(WHOLE.files.items.map(f => f.path))
    const head = (p: string) => $$('[data-diff-file]').find(h => h.getAttribute('data-diff-file') === p)!.textContent
    expect(head('a.txt')).toBe('changeda.txt+2 −1')
    expect(head('big.txt')).toBe('addedbig.txt')
    expect(head('名 "q".txt')).toBe('added名 "q".txt+1 −0')
    expect($$('[data-note]').map(n => n.getAttribute('data-note'))).toEqual(['omitted', 'binary', 'noLines', 'noLines'])
    expect(host.textContent).toContain('mode 100644 → 100755')
    // A direction mark is drawn as its code point, never acting on the text around it.
    expect(host.textContent).toContain('x⟨U+202E⟩y')
    expect(host.textContent).not.toContain('‮')
    const lines = $$('[data-line]').map(l => [l.getAttribute('data-line'), l.textContent])
    expect(lines.slice(0, 5)).toEqual([
      ['context', '11 1'],
      ['delete', '2-2'],
      ['insert', '2+two'],
      ['context', '33 3'],
      ['insert', '4+4'],
    ])
    expect($('[data-read-at]')!.textContent).toMatch(/^read /)
  })

  it('the tree is whole from the first page; a file not read yet is read up to, a page at a time, and picked', async () => {
    svc.answer = answering({ first: FIRST, second: SECOND })
    await show(LINES, 4)
    await settle()
    expect($$('[data-file-row]').length).toBe(WHOLE.paths!.length)
    expect(svc.reads).toEqual([{ line: 'l2' }])
    const target = $$('[data-file-row]').find(r => r.getAttribute('data-file-row') === 'sub')!
    await act(async () => target.querySelector('button')!.click())
    await settle()
    expect(svc.reads).toEqual([{ line: 'l2' }, { line: 'l2', after: 'p1' }])
    expect(Number($('[data-diff-list]')!.getAttribute('data-rows'))).toBeGreaterThan(20)
    expect(target.className).toContain('picked')
  })

  it('a commit picked reads that commit; the line’s commits stay listed', async () => {
    svc.answer = answering({ first: WHOLE, commit: ONE })
    await show(LINES)
    await settle()
    const commits = () => [...$<HTMLSelectElement>('[data-commit-picker]')!.options].map(o => o.value)
    expect(commits()).toEqual(['', ...WHOLE.commits!.map(c => c.hash)])
    await choose($<HTMLSelectElement>('[data-commit-picker]')!, C1)
    await settle()
    expect(svc.reads.at(-1)).toEqual({ line: 'l2', commit: C1 })
    expect($$('[data-diff-file]').map(h => h.getAttribute('data-diff-file'))).toEqual(['a.txt'])
    expect(commits()).toEqual(['', ...WHOLE.commits!.map(c => c.hash)])
  })

  it('"read again" reads the line afresh; nothing else does', async () => {
    svc.answer = answering({ first: WHOLE })
    await show(LINES)
    await settle()
    await show(LINES)
    await settle()
    expect(svc.reads.length).toBe(1)
    await act(async () => $<HTMLButtonElement>('[data-read-again]')!.click())
    await settle()
    expect(svc.reads).toEqual([{ line: 'l2' }, { line: 'l2' }])
  })

  it('a refusal is shown in place, in the dictionary’s words, with "try again"', async () => {
    svc.answer = () => Promise.reject(new Refused(422, { kind: 'invalid', code: 'diff.unreadable', params: { line: 'l2' }, message: 'cannot be read' }))
    await show(LINES)
    await settle()
    expect($('[data-failed]')!.textContent).toContain('its repository, its branch or its base is not there')
    svc.answer = answering({ first: WHOLE })
    await act(async () => $<HTMLButtonElement>('[data-failed] button')!.click())
    await settle()
    expect($('[data-failed]')).toBeNull()
    expect($$('[data-diff-file]').length).toBe(WHOLE.files.items.length)
  })
})
