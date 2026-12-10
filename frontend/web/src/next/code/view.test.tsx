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
import { OpenBox, OpenBoxContext } from '../chat/openBox'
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

let root: Root, host: HTMLDivElement, box: OpenBox
beforeEach(() => {
  box = new OpenBox()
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
        <OpenBoxContext.Provider value={box}>
          <VirtuosoMockContext.Provider value={{ viewportHeight: rows * 20, itemHeight: 20 }}>
            <CodeView address={{ kind: 'intent', project: 'p', intent: 'i', view: 'code' }} parts={parts(lines)} />
          </VirtuosoMockContext.Provider>
        </OpenBoxContext.Provider>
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

describe('picked lines (5.2, 7.1)', () => {
  /** The first line of the diff whose code is `text` (a line is its numbers, its code, and the pick's buttons on the last). */
  const lineOf = (text: string) => $$('[data-line]').find(l => l.children[1]?.textContent === text)!
  const press = (line: HTMLElement, shift = false) =>
    act(async () => void line.querySelector('[data-gutter]')!.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, button: 0, shiftKey: shift })))
  const enter = (line: HTMLElement) => act(async () => void line.dispatchEvent(new MouseEvent('mouseover', { bubbles: true })))
  const release = () => act(async () => void window.dispatchEvent(new MouseEvent('mouseup', { bubbles: true })))
  const picked = () => $$('[data-picked]').map(l => l.children[1]!.textContent)
  const actions = () => $$('[data-pick-actions] button').map(b => b.textContent)
  const added: string[] = []
  const reading = async () => {
    added.length = 0
    svc.answer = answering({ first: WHOLE })
    await show(LINES)
    await settle()
  }

  it('a press on the numbers, then Shift and a press: the lines between, the buttons on the last; "add to message" adds their text and clears the pick', async () => {
    box.open(t => added.push(t))
    await reading()
    await press(lineOf('two'))
    await release()
    await press(lineOf('4'), true)
    await release()
    expect(picked()).toEqual(['two', '3', '4'])
    expect(lineOf('4').querySelector('[data-pick-actions]')).not.toBeNull()
    expect($$('[data-pick-actions]').length).toBe(1)
    expect(actions()).toEqual(['Add to message', 'Copy'])
    await act(async () => $$('[data-pick-actions] button')[0]!.click())
    expect(added).toEqual(['`a.txt` L2-4\n```txt\ntwo\n3\n4\n```'])
    expect(picked()).toEqual([])
  })

  it('a drag over the numbers picks what it passes; a removed line keeps its mark in a diff block; removed lines alone are named by their old numbers', async () => {
    box.open(t => added.push(t))
    await reading()
    await press(lineOf('2'))
    await enter(lineOf('two'))
    await enter(lineOf('3'))
    await release()
    await enter(lineOf('4'))
    expect(picked()).toEqual(['2', 'two', '3'])
    await act(async () => $$('[data-pick-actions] button')[0]!.click())
    await press(lineOf('bye'))
    await release()
    await act(async () => $$('[data-pick-actions] button')[0]!.click())
    expect(added).toEqual(['`a.txt` L2-3\n```diff\n-2\n+two\n 3\n```', '`gone.txt` L1 (removed)\n```diff\n-bye\n```'])
  })

  it('a pick stays in one file: Shift and a press in another starts a new one; Esc clears it, and a press elsewhere', async () => {
    await reading()
    await press(lineOf('two'))
    await release()
    await press(lineOf('bye'), true)
    await release()
    expect(picked()).toEqual(['bye'])
    await act(async () => void document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' })))
    expect(picked()).toEqual([])
    await press(lineOf('two'))
    await release()
    await act(async () => void $('[data-diff-file]')!.dispatchEvent(new MouseEvent('mousedown', { bubbles: true })))
    expect(picked()).toEqual([])
  })

  it('no conversation open: "copy" alone, and it copies the same text', async () => {
    const copied: string[] = []
    vi.stubGlobal('navigator', { ...navigator, clipboard: { writeText: async (t: string) => void copied.push(t) } })
    await reading()
    await press(lineOf('two'))
    await release()
    expect(actions()).toEqual(['Copy'])
    await act(async () => $$('[data-pick-actions] button')[0]!.click())
    expect(copied).toEqual(['`a.txt` L2\n```txt\ntwo\n```'])
    vi.unstubAllGlobals()
  })

  it('by the keyboard: one tab stop among the numbers, the arrows move it, Enter picks, Shift+arrow extends, the buttons are the next tab stops, Esc clears', async () => {
    box.open(t => added.push(t))
    await reading()
    const stops = () => $$('[data-gutter]').filter(g => g.tabIndex === 0)
    expect(stops()).toEqual([lineOf('1').querySelector('[data-gutter]')])
    const key = (k: string, shift = false) =>
      act(async () => void (document.activeElement as HTMLElement).dispatchEvent(new KeyboardEvent('keydown', { key: k, shiftKey: shift, bubbles: true })))
    await act(async () => stops()[0]!.focus())
    await key('ArrowDown')
    await key('ArrowDown')
    expect(document.activeElement).toBe(lineOf('two').querySelector('[data-gutter]'))
    expect(stops()).toEqual([lineOf('two').querySelector('[data-gutter]')])
    expect(document.activeElement!.getAttribute('aria-label')).toBe('Pick line 2')
    await key('Enter')
    expect(picked()).toEqual(['two'])
    await key('ArrowDown', true)
    await key('ArrowDown', true)
    expect(picked()).toEqual(['two', '3', '4'])
    expect(document.activeElement).toBe(lineOf('4').querySelector('[data-gutter]'))
    // The next tab stops after the focused numbers are the pick's own buttons.
    const tabbable = [...host.querySelectorAll<HTMLElement>('button, input, select, [tabindex]')].filter(e => e.tabIndex >= 0)
    const at = tabbable.indexOf(document.activeElement as HTMLElement)
    expect(tabbable.slice(at + 1, at + 3).map(b => b.textContent)).toEqual(['Add to message', 'Copy'])
    await key('ArrowUp')
    await key(' ')
    expect(picked()).toEqual(['3'])
    await key('Escape')
    expect(picked()).toEqual([])
  })

  it("a file's menu in the tree adds its path alone, as a code span that keeps its characters", async () => {
    box.open(t => added.push(t))
    await reading()
    const row = $$('[data-file-row]').find(r => r.getAttribute('data-file-row') === '名 "q".txt')!
    await act(async () => row.querySelector<HTMLButtonElement>('[data-file-menu]')!.click())
    const item = [...document.querySelectorAll<HTMLButtonElement>('[role="dialog"] button')].find(b => b.textContent === 'Add the path to message')!
    await act(async () => item.click())
    expect(added).toEqual(['`名 "q".txt`'])
  })
})
