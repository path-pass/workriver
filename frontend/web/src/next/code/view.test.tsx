// The code view (page.md 5.2), fed the route's own answers (__fixtures__/diff.ts: route.json is
// what crates/workriver/tests/entry.rs reads through the route): the line picker, the commit
// picker, every kind of change drawn, pages read when needed, "read again", a refusal in place.
import i18n from 'i18next'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { VirtuosoMockContext } from 'react-virtuoso'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Refused, Unreachable } from '../api/client'
import { Live } from '../api/live'
import type { CodeCopy, CodeReason, IntentOne, Line, LineCode, LineDiff, MachineLink } from '../api/wire'
import { LiveContext } from '../api/useLive'
import { OpenBox, OpenBoxContext } from '../chat/openBox'
import { C1, EXPANDING, FIRST, ONE, ROUTE, SECOND, WHOLE, WHOLE_FILES } from './__fixtures__/diff'
import { CodeView } from './View'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const svc = vi.hoisted(() => ({
  reads: [] as { line: string; commit?: string; after?: string }[],
  answer: (_: { line: string; commit?: string; after?: string }): Promise<unknown> => Promise.resolve(undefined),
  wholes: [] as { line: string; commit?: string; reading: string; path: string }[],
  whole: (_: { path: string }): Promise<unknown> => Promise.resolve(undefined),
  codes: [] as string[],
  code: undefined as LineCode | undefined,
}))
vi.mock('../api/calls', () => ({
  lineDiff: (line: string, way: { commit?: string; after?: string } = {}) => {
    const asked = { line, ...way }
    svc.reads.push(asked)
    return svc.answer(asked)
  },
  lineWhole: (line: string, way: { commit?: string; reading: string; path: string }) => {
    const asked = { line, ...way }
    svc.wholes.push(asked)
    return svc.whole(asked)
  },
  lineCode: (line: string) => {
    svc.codes.push(line)
    return Promise.resolve({ ...svc.code })
  },
  project: async () => ({ project: { id: 'p' }, repositories: [{ id: 'r1', name: 'app' }] }),
}))
// The list's width, counted: it walks every character of every row, so it is worked out once a list of rows.
const widest = vi.hoisted(() => ({ calls: 0 }))
vi.mock('./rows', async real => {
  const rows = await real<typeof import('./rows')>()
  return { ...rows, widest: (r: Parameters<typeof rows.widest>[0]) => (widest.calls++, rows.widest(r)) }
})

const line = (id: string, more: Partial<Line>): Line => ({ id, intent: 'i', no: 1, title: id, repository: 'r1', branch: `feat/${id}`, base: 'main', worktree: null, state: 'open', handoff: null, ...more })
const LINES = [line('l1', { state: 'closed' }), line('l2', {}), line('l3', { state: 'dropped' })]
const parts = (lines: Line[]): IntentOne => ({ intent: { id: 'i', no: 14 } as IntentOne['intent'], lines })

/** Each read answered from `pages`: the first page, a page read on, one commit's. */
const answering = (pages: { first: LineDiff; second?: LineDiff; commit?: LineDiff }) => (a: { commit?: string; after?: string }) =>
  Promise.resolve(a.commit ? pages.commit : a.after ? pages.second : pages.first)

/** What the service holds of the line's code, from now on. */
const holding = (copy: CodeCopy) => {
  svc.code = { line: 'l2', copy, machine: { id: 'm', name: 'desk-mini', link: { state: 'connected' } } }
}

let root: Root, host: HTMLDivElement, box: OpenBox
beforeEach(() => {
  svc.codes = []
  holding({ state: 'held', pair: 'p1', current: true })
  box = new OpenBox()
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  svc.reads = []
  svc.wholes = []
})
afterEach(() => {
  // The choice of one file alone lives as long as the page: a test that ends in it gives the list back.
  act(() => host.querySelector<HTMLButtonElement>('[data-all-files]')?.click())
  act(() => root.unmount())
  host.remove()
})

const live = new Live({ hidden: () => false }, () => 0)
/** The view, its list drawing `rows` rows at a time. */
const show = (lines: Line[], rows = 200, at: { line?: string; commit?: string } = {}) =>
  act(async () =>
    root.render(
      <LiveContext.Provider value={live}>
        <OpenBoxContext.Provider value={box}>
          <VirtuosoMockContext.Provider value={{ viewportHeight: rows * 20, itemHeight: 20 }}>
            <TooltipProvider>
              <CodeView address={{ kind: 'intent', project: 'p', intent: 'i', view: 'code', ...at }} parts={parts(lines)} />
            </TooltipProvider>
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
  it('none yet: says so, and reads nothing', async () => {
    await show([])
    expect($('[data-no-line]')!.textContent).toBe('This intent has no line yet.')
    expect(svc.reads).toEqual([])
  })

  it('the picker lists the lines, by branch and repository, an ended one in words; the first open one is read, once', async () => {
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

describe('opened by an address', () => {
  it('at a commit of a line: that line and that commit are picked, and another is picked from there as ever', async () => {
    svc.answer = answering({ first: FIRST, commit: ONE })
    await show(LINES, 200, { line: 'l1', commit: C1 })
    await settle()
    expect($<HTMLSelectElement>('[data-line-picker]')!.value).toBe('l1')
    expect(svc.reads).toEqual([{ line: 'l1', commit: C1 }])
    await choose($<HTMLSelectElement>('[data-line-picker]')!, 'l2')
    await settle()
    // The commit was the first line's.
    expect(svc.reads.filter(r => !r.after)).toEqual([{ line: 'l1', commit: C1 }, { line: 'l2' }])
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
    expect(head('a.txt')).toBe('changeda.txt+2 −1changeswhole file')
    expect(head('big.txt')).toBe('addedbig.txt')
    expect(head('名 "q".txt')).toBe('added名 "q".txt+1 −0')
    expect($$('[data-note]').map(n => n.getAttribute('data-note'))).toEqual(['omitted', 'binary', 'noLines', 'noLines'])
    // git's lines about a file, as written: a mode, a type change's two kinds, a binary file.
    expect($$('[data-head]').map(n => n.textContent)).toContain('old mode 100644')
    expect(host.textContent).toContain('old mode 100644new mode 100755')
    expect(host.textContent).toContain('deleted file mode 100644new file mode 120000')
    expect(host.textContent).toContain('Binary files a/bin.dat and b/bin.dat differ')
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

  it("a path's joiner and presentation selector are shown even between pictographs (no emoji exception), in the tree, its label and the file's head", async () => {
    const path = 'a\u{1f468}\u200d\u{1f469}\u2764\ufe0f.txt'
    const shown = 'a\u{1f468}⟨U+200D⟩\u{1f469}\u2764⟨U+FE0F⟩.txt'
    svc.answer = answering({ first: { ...WHOLE, paths: [{ path, status: 'M' }], more_paths: 0, files: { items: [{ ...WHOLE.files.items[0]!, path }] } } })
    await show(LINES)
    await settle()
    const row = $$('[data-file-row]')[0]!
    expect(row.textContent).toContain(shown)
    expect(row.querySelector('button')!.getAttribute('aria-label')).toBe(shown)
    expect($$('[data-diff-file]')[0]!.textContent).toContain(shown)
  })

  it("a commit's date that does not parse and a status not known are drawn visible: in the picker, the tree (its title and label) and the file's head", async () => {
    const odd = `M${'\u202E'}`
    const path = WHOLE.files.items[0]!.path
    svc.answer = answering({
      first: {
        ...WHOLE,
        commits: [{ ...WHOLE.commits![0]!, date: `soon${'\u202E'}` }],
        paths: [{ path, status: odd }],
        more_paths: 0,
        files: { items: [{ ...WHOLE.files.items[0]!, status: odd }] },
      },
    })
    await show(LINES)
    await settle()
    expect($<HTMLSelectElement>('[data-commit-picker]')!.options[1]!.textContent).toContain('soon⟨U+202E⟩')
    const mark = $$('[data-file-row]')[0]!.querySelector('span[title]')!
    expect([mark.textContent, mark.getAttribute('title'), mark.getAttribute('aria-label')]).toEqual(Array(3).fill('M⟨U+202E⟩'))
    expect($$('[data-diff-file]')[0]!.textContent).toContain('M⟨U+202E⟩')
    expect(host.innerHTML).not.toContain('\u202E')
  })

  it('a first page that lists some of the paths: the tree says how many more are not listed; the count of files is all of them', async () => {
    const left = ROUTE.paths.length - 3
    svc.answer = answering({ first: { ...WHOLE, paths: ROUTE.paths.slice(0, 3), more_paths: left } })
    await show(LINES)
    await settle()
    expect($$('[data-file-row]')).toHaveLength(3)
    expect($('[data-more-paths]')!.textContent).toBe(`${left} more files not listed`)
    expect(host.textContent).toContain(`${ROUTE.paths.length} files`)
  })

  it('every file in one list first; a file picked in the tree, not read yet, is read up to a page at a time and shown alone, its head held above it', async () => {
    svc.answer = answering({ first: FIRST, second: SECOND })
    await show(LINES, 4)
    await settle()
    expect($('[data-alone]')).toBeNull()
    expect($$('[data-file-row]').length).toBe(WHOLE.paths!.length)
    expect(svc.reads).toEqual([{ line: 'l2' }])
    const target = $$('[data-file-row]').find(r => r.getAttribute('data-file-row') === 'sub')!
    await act(async () => target.querySelector('button')!.click())
    await settle()
    expect(svc.reads).toEqual([{ line: 'l2' }, { line: 'l2', after: 'p1' }])
    expect($('[data-alone]')!.getAttribute('data-alone')).toBe('sub')
    expect($('[data-file-of]')!.textContent).toBe('15 of 17')
    // Its head is above the list, not a row of it; its rows are its own alone.
    expect($('[data-alone] > div [data-diff-file]')!.getAttribute('data-diff-file')).toBe('sub')
    expect($$('[data-diff-list] [data-diff-file]')).toEqual([])
    expect($$('[data-line]').map(l => l.children[1]!.textContent)).toEqual([`Subproject commit ${'1'.repeat(40)}`])
    expect(target.className).toContain('picked')
    await act(async () => $<HTMLButtonElement>('[data-all-files]')!.click())
    await settle()
    expect($('[data-alone]')).toBeNull()
    expect(Number($('[data-diff-list]')!.getAttribute('data-rows'))).toBeGreaterThan(20)
  })

  it('a file alone: previous / next file by its buttons and by J / K, not past either end nor while typing; the choice is kept for the next reading until "all files"', async () => {
    svc.answer = answering({ first: WHOLE, commit: ONE })
    await show(LINES)
    await settle()
    const alone = () => $('[data-alone]')?.getAttribute('data-alone')
    const row = (p: string) => $$('[data-file-row]').find(r => r.getAttribute('data-file-row') === p)!
    const key = (k: string, target: EventTarget = window) => act(async () => void target.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true })))
    await act(async () => row('bidi.txt').querySelector('button')!.click())
    expect(alone()).toBe('bidi.txt')
    await key('k')
    expect(alone()).toBe('a.txt')
    expect($<HTMLButtonElement>('[data-previous-file]')!.disabled).toBe(true)
    await key('k')
    expect(alone()).toBe('a.txt')
    await key('j')
    await key('j')
    expect(alone()).toBe('big.txt')
    await act(async () => $<HTMLButtonElement>('[data-previous-file]')!.click())
    expect(alone()).toBe('bidi.txt')
    await act(async () => $<HTMLButtonElement>('[data-next-file]')!.click())
    expect(alone()).toBe('big.txt')
    await key('j', $<HTMLSelectElement>('[data-commit-picker]')!)
    expect(alone()).toBe('big.txt')
    await choose($<HTMLSelectElement>('[data-commit-picker]')!, C1)
    await settle()
    expect([alone(), $<HTMLButtonElement>('[data-next-file]')!.disabled]).toEqual(['a.txt', true])
    await act(async () => $<HTMLButtonElement>('[data-all-files]')!.click())
    await choose($<HTMLSelectElement>('[data-commit-picker]')!, '')
    await settle()
    expect(alone()).toBeUndefined()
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

  it.each([
    ['en', 'git_too_old', 'desk-mini has Git 2.43.0. Reading code requires Git 2.45 or newer.'],
    ['zh-CN', 'git_too_old', 'desk-mini 的 Git 版本是 2.43.0。读取代码需要 Git 2.45 或更高版本。'],
    ['ja', 'git_too_old', 'desk-mini の Git は 2.43.0 です。コードを読むには Git 2.45 以上が必要です。'],
    ['zh-CN', 'no_git', 'desk-mini 上找不到 Git。读取代码需要 Git 2.45 或更高版本。'],
    ['zh-CN', 'at_the_cut', '这个提交不能单独看：副本里没有它的上一个提交。'],
    ['zh-CN', 'unreadable', '这条线的代码副本读不出来。'],
  ])('says in %s why the code cannot be read: %s', async (language, code, words) => {
    svc.answer = () => Promise.reject(new Refused(422, { kind: 'invalid', code: `diff.${code}`, params: { machine: 'desk-mini', found: '2.43.0', required: '2.45' }, message: 'the service’s own words' }))
    try {
      await i18n.changeLanguage(language)
      await show(LINES)
      await settle()
      expect($('[data-failed]')!.textContent).toContain(words)
    } finally {
      await act(async () => void (await i18n.changeLanguage('en')))
    }
  })

  it('a refusal is shown in place, in the dictionary’s words, with "try again"', async () => {
    svc.answer = () => Promise.reject(new Refused(422, { kind: 'invalid', code: 'diff.unreadable', params: { line: 'l2' }, message: 'cannot be read' }))
    await show(LINES)
    await settle()
    expect($('[data-failed]')!.textContent).toContain('The copy of this line’s code could not be read.')
    svc.answer = answering({ first: WHOLE })
    await act(async () => $<HTMLButtonElement>('[data-failed] button')!.click())
    await settle()
    expect($('[data-failed]')).toBeNull()
    expect($$('[data-diff-file]').length).toBe(WHOLE.files.items.length)
  })
})

/** A notice of code. The page reads at most once per 0.2 s. */
const told = async (tell = () => live.notice({ kinds: ['code'] })) => {
  await act(async () => tell())
  await act(async () => new Promise(r => setTimeout(r, 250)))
}
/** The one quiet line over the code. */
const hint = () => $('[data-code-hint]')!.textContent

describe('a notice of code', () => {
  const notArrived = () => Promise.reject(new Refused(422, { kind: 'invalid', code: 'diff.not_arrived', params: { line: 'l2' }, message: 'no code yet' }))

  it('no code had come: what there is of it is read at each notice, and the code itself once it has', async () => {
    holding({ state: 'none' })
    svc.answer = notArrived
    await show([line('l2', {})])
    await settle()
    expect([svc.codes, svc.reads.length]).toEqual([['l2'], 1])
    await told()
    expect([svc.codes.length, svc.reads.length]).toEqual([2, 1])
    holding({ state: 'held', pair: 'p1', current: true })
    svc.answer = answering({ first: WHOLE })
    await told()
    await settle()
    expect([svc.codes.length, svc.reads.length]).toEqual([3, 2])
    expect($$('[data-diff-file]').length).toBe(WHOLE.files.items.length)
  })

  it('a copy lost again since it was said to be there: the code is read once for each answer, not for ever', async () => {
    svc.answer = notArrived
    await show([line('l2', {})])
    await settle()
    await settle()
    expect(svc.reads.length).toBe(2)
    await told()
    expect(svc.reads.length).toBe(3)
  })

  it('the connection lost as the first code is read: it is read again once it is back, and no more', async () => {
    holding({ state: 'none' })
    svc.answer = notArrived
    await show([line('l2', {})])
    await settle()
    holding({ state: 'held', pair: 'p1', current: true })
    svc.answer = () => Promise.reject(new Unreachable('/api/lines/l2/diff'))
    await told()
    await settle()
    expect(svc.reads.length).toBe(2)
    svc.answer = answering({ first: WHOLE })
    await told(() => live.first())
    await settle()
    expect([svc.codes.length, svc.reads.length]).toEqual([3, 3])
    expect($$('[data-diff-file]').length).toBe(WHOLE.files.items.length)
    await told()
    expect(svc.reads.length).toBe(3)
  })

  it('newer code than what is shown is said, and what is shown stays until "read again"', async () => {
    svc.answer = answering({ first: { ...WHOLE, pair: 'p1' } })
    await show([line('l2', {})])
    await settle()
    expect(hint()).toBe('')
    const shown = $('[data-diff-file]')
    holding({ state: 'held', pair: 'p2', current: true })
    svc.answer = answering({ first: { ...ONE, commit: undefined, pair: 'p2' } })
    await told()
    expect(hint()).toBe('Newer code has arrived.')
    expect([svc.codes.length, svc.reads.length]).toEqual([2, 1])
    expect($('[data-diff-file]')).toBe(shown)
    await act(async () => $<HTMLButtonElement>('[data-read-again]')!.click())
    await settle()
    expect(hint()).toBe('')
    expect($$('[data-diff-file]').map(f => f.getAttribute('data-diff-file'))).toEqual(['a.txt'])
  })

  it('"read again" before the notice has come: what there is of the code is asked once more, after the code, and the code is not read again for it', async () => {
    svc.answer = answering({ first: { ...WHOLE, pair: 'p1' } })
    await show([line('l2', {})])
    await settle()
    let answered = (_: LineDiff) => {}
    svc.answer = () => new Promise<LineDiff>(r => (answered = r))
    await told(() => $<HTMLButtonElement>('[data-read-again]')!.click())
    expect([svc.codes.length, svc.reads.length]).toEqual([1, 2])
    holding({ state: 'held', pair: 'p2', current: true })
    await told(() => answered({ ...ONE, commit: undefined, pair: 'p2' }))
    expect(hint()).toBe('')
    expect([svc.codes.length, svc.reads.length]).toEqual([2, 2])
  })

  it('a copy that is back is read by "try again", and no longer said to be unreadable', async () => {
    holding({ state: 'unreadable' })
    svc.answer = () => Promise.reject(new Refused(422, { kind: 'invalid', code: 'diff.unreadable', params: { line: 'l2' }, message: 'the service’s own words' }))
    await show([line('l2', {})])
    await settle()
    expect($('[data-failed]')).not.toBeNull()
    holding({ state: 'held', pair: 'p1', current: true })
    svc.answer = answering({ first: { ...WHOLE, pair: 'p1' } })
    await told(() => $<HTMLButtonElement>('[data-failed] button')!.click())
    expect(hint()).toBe('')
    expect([svc.codes.length, svc.reads.length]).toEqual([2, 2])
  })

  it('a commit alone has newer code said the same', async () => {
    svc.answer = answering({ first: { ...WHOLE, pair: 'p1' }, commit: { ...ONE, pair: 'p1' } })
    await show([line('l2', {})])
    await settle()
    await choose($<HTMLSelectElement>('[data-commit-picker]')!, C1)
    await settle()
    expect(hint()).toBe('')
    holding({ state: 'held', pair: 'p2', current: true })
    await told()
    expect(hint()).toBe('Newer code has arrived.')
  })
})

describe('what is said of a line’s code (machines.md 5.6), in the words the user confirmed', () => {
  beforeEach(() => act(async () => void (await i18n.changeLanguage('zh-CN'))))
  afterEach(() => act(async () => void (await i18n.changeLanguage('en'))))
  const HELD: CodeCopy = { state: 'held', pair: 'p1', current: true }
  const NONE: CodeCopy = { state: 'none' }
  const SINCE = new Date().setHours(14, 2, 0, 0)
  const CUT: MachineLink = { state: 'cut_off', since_ms: SINCE }
  /** What failed, on the line's own machine if no other is named. */
  type Failed = Omit<CodeReason, 'machine'> & { machine?: string }
  type Said = { copy?: CodeCopy; link?: MachineLink; failed?: Failed; line?: Partial<Line> }
  /** The view of a line of which the service says this: its code when the copy holds some, else the refusal. */
  const said = async ({ copy = HELD, link = { state: 'connected' }, failed, line: more }: Said) => {
    svc.code = { line: 'l2', copy, failed: failed && { machine: 'desk-mini', ...failed }, machine: { id: 'm', name: 'desk-mini', link } }
    const refused = (code: string) => () => Promise.reject(new Refused(422, { kind: 'invalid', code, params: { line: 'l2' }, message: 'the service’s own words' }))
    svc.answer = copy.state === 'held' ? answering({ first: { ...WHOLE, pair: 'p1' } }) : refused(copy.state === 'none' ? 'diff.not_arrived' : 'diff.unreadable')
    await show([line('l2', more ?? {})])
    await settle()
  }

  it.each<[string, Said, string]>([
    ['all is well', {}, ''],
    ['cut off', { link: CUT }, 'desk-mini 从 14:02 起断线 · 这可能不是最新的代码'],
    ['removed', { link: { state: 'removed' } }, 'desk-mini 已移除 · 这可能不是最新的代码'],
    ['too old', { link: { state: 'too_old' } }, 'desk-mini 上的 workriver 太旧，不会传代码。请在那台机器上更新。'],
    ['the branch or the base changed', { copy: { ...HELD, current: false } }, '这条线的分支或基线改过。这是改之前的代码。'],
    ['no base', { failed: { kind: 'no_base' }, line: { base: 'main' } }, '较新的代码没有传来：在 desk-mini 上找不到基线 main'],
    ['a partial clone', { failed: { kind: 'partial' } }, '较新的代码没有传来：desk-mini 上的仓库是部分克隆，缺少文件'],
    ['not in time', { failed: { kind: 'timed_out' } }, '较新的代码没有传来：desk-mini 上的 git 没有在限定时间内完成'],
    ['the folder is away', { failed: { kind: 'no_root' } }, '较新的代码没有传来：存放代码副本的文件夹不在'],
    ['another format', { failed: { kind: 'other_format' } }, '较新的代码没有传来：desk-mini 上的仓库和副本的 git 格式不同'],
    ['refused', { failed: { kind: 'refused', detail: 'hook ‮declined' } }, '较新的代码没有传来：git 拒绝了这次复制：hook ⟨U+202E⟩declined'],
    ['git failed', { failed: { kind: 'other', detail: 'disk full' } }, '较新的代码没有传来：desk-mini 上的 git 出错：disk full'],
    ['no git there', { failed: { kind: 'no_git', required: '2.45' } }, '较新的代码没有传来：desk-mini 上找不到 Git。读取代码需要 Git 2.45 或更高版本。'],
    ['an old git there', { failed: { kind: 'git_too_old', found: '2.40.1', required: '2.45' } }, '较新的代码没有传来：desk-mini 的 Git 版本是 2.40.1。读取代码需要 Git 2.45 或更高版本。'],
    ['no git on the always-on machine', { failed: { kind: 'no_git', machine: 'server', required: '2.45' } }, '较新的代码没有传来：server 上找不到 Git。读取代码需要 Git 2.45 或更高版本。'],
    ['an old git on it', { failed: { kind: 'git_too_old', machine: 'server', found: '2.40.1', required: '2.45' } }, '较新的代码没有传来：server 的 Git 版本是 2.40.1。读取代码需要 Git 2.45 或更高版本。'],
    ['not in time on it', { failed: { kind: 'timed_out', machine: 'server' } }, '较新的代码没有传来：server 上的 git 没有在限定时间内完成'],
    ['a rare reason', { failed: { kind: 'bad_config' } }, '较新的代码没有传来：存取代码时出错，具体原因在 workriver 的日志里'],
    ['a reason not known here', { failed: { kind: 'of_a_later_version' } }, '较新的代码没有传来：存取代码时出错，具体原因在 workriver 的日志里'],
  ])('over the code: %s', async (_, what, words) => {
    await said(what)
    expect(hint()).toBe(words)
    expect($$('[data-diff-file]').length).toBe(WHOLE.files.items.length)
  })

  it.each<[string, Said, string]>([
    ['on its way, or the branch is not made', { copy: NONE }, '还没有代码传来。'],
    ['the machine never connected', { copy: NONE, link: { state: 'never_connected' } }, '还没有代码传来。'],
    ['cut off', { copy: NONE, link: CUT }, 'desk-mini 从 14:02 起断线 · 还没有代码传来'],
    ['too old', { copy: NONE, link: { state: 'too_old' } }, 'desk-mini 上的 workriver 太旧，不会传代码。请在那台机器上更新。'],
    ['failed', { copy: NONE, failed: { kind: 'no_base' }, line: { base: 'main' } }, '代码没有传来：在 desk-mini 上找不到基线 main'],
    ['the line is closed', { copy: NONE, line: { state: 'closed' } }, '这条线没有代码传来。'],
    ['the machine is removed', { copy: NONE, link: { state: 'removed' } }, '这条线没有代码传来。'],
  ])('in the place of the code, once: %s', async (_, what, words) => {
    await said(what)
    expect($('[data-no-code-yet]')!.textContent).toBe(words)
    expect(hint()).toBe('')
  })

  it('a machine cut off while its code is shown is said then: that notice is of the machines, not of the code', async () => {
    await said({})
    svc.code = { ...svc.code!, machine: { id: 'm', name: 'desk-mini', link: CUT } }
    await told(() => live.notice({ kinds: ['projects'] }))
    expect(hint()).toBe('desk-mini 从 14:02 起断线 · 这可能不是最新的代码')
    expect(svc.reads.length).toBe(1)
  })

  it('a copy that cannot be read is said in the place of the code; over code that is shown, on the line', async () => {
    await said({ copy: { state: 'unreadable' } })
    expect($('[data-failed]')!.textContent).toContain('这条线的代码副本读不出来。')
    expect(hint()).toBe('')
    await said({ copy: { state: 'unreadable', reason: { kind: 'no_root', machine: 'server' } }, failed: { kind: 'no_root' } })
    await told()
    expect(hint()).toBe('代码没有传来：存放代码副本的文件夹不在')
  })

  it('code that is shown whose copy is lost or broken since: the first is brought again and not said', async () => {
    await said({})
    svc.code = { ...svc.code!, copy: NONE }
    await told()
    expect(hint()).toBe('')
    svc.code = { ...svc.code!, copy: { state: 'unreadable' } }
    await told()
    expect(hint()).toBe('这条线的代码副本读不出来。')
    expect(svc.reads.length).toBe(1)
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

  it('a pick draws the list again without measuring its rows again: their width is worked out once a list of rows', async () => {
    await reading()
    const before = widest.calls
    await press(lineOf('two'))
    await enter(lineOf('3'))
    await release()
    expect(picked()).toEqual(['two', '3'])
    expect(widest.calls).toBe(before)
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

  it('Esc of an input method, in a box beside the code, leaves the lines picked', async () => {
    await reading()
    await press(lineOf('two'))
    await release()
    const field = document.createElement('textarea')
    document.body.append(field)
    const esc = (its: KeyboardEventInit) => act(async () => void field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, ...its })))
    await esc({ isComposing: true })
    await esc({ keyCode: 229 })
    expect(picked()).toEqual(['two'])
    await esc({})
    expect(picked()).toEqual([])
    field.remove()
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

describe("lines not shown, and a file whole (5.2), fed the route's whole.json", () => {
  const lineOf = (text: string) => $$('[data-line]').find(l => l.children[1]?.textContent === text)
  /** The rows of the file at `path`, from its head to the next head. */
  const fileRows = (path: string) => {
    const rows = $$('[data-diff-list] [data-index]')
    const at = rows.findIndex(r => r.querySelector(`[data-diff-file="${path}"]`))
    const end = rows.findIndex((r, k) => k > at && r.querySelector('[data-diff-file]'))
    return rows.slice(at, end < 0 ? undefined : end).map(r => r.firstElementChild!.firstElementChild as HTMLElement)
  }
  const gaps = (path: string) => fileRows(path).flatMap(r => [...r.querySelectorAll<HTMLElement>('[data-gap]')])
  const click = (el: Element) => act(async () => (el as HTMLElement).click())
  const button = (row: Element, which: string) => row.querySelector<HTMLButtonElement>(`[data-show="${which}"]`)!
  const reading = async () => {
    svc.answer = () => Promise.resolve(EXPANDING)
    svc.whole = a => Promise.resolve({ line: 'l2', from: EXPANDING.from, to: EXPANDING.to, file: WHOLE_FILES.whole[a.path as keyof typeof WHOLE_FILES.whole] })
    await show(LINES, 2000)
    await settle()
  }

  it('between hunks: how many lines are not shown and "show"; below the last, "lines below"; none above a hunk at line 1; nothing read', async () => {
    await reading()
    expect(gaps('long.ts').map(g => [g.getAttribute('data-gap'), g.textContent])).toEqual([
      ['1', '21 lines not shown·show'],
      ['2', '22 lines not shown·show'],
      ['3', 'Lines below not shown·show'],
    ])
    expect(svc.wholes).toEqual([])
  })

  it('the first "show" reads the file whole once, in the reading, and shows that gap with both numbers; every later "show" reads nothing', async () => {
    await reading()
    await click(button(gaps('long.ts')[0]!, 'all'))
    await settle()
    expect(svc.wholes).toEqual([{ line: 'l2', reading: 'a-reading', path: 'long.ts' }])
    expect(lineOf('let v6 = 6')!.textContent).toBe('66 let v6 = 6')
    // The gap's button went: the first line it showed has the focus, and is the diff's tab stop.
    expect(document.activeElement).toBe(lineOf('let v6 = 6')!.querySelector('[data-gutter]'))
    expect(lineOf('let v26 = 26')).toBeDefined()
    expect(gaps('long.ts').map(g => g.getAttribute('data-gap'))).toEqual(['2'])
    await click(button(gaps('long.ts')[0]!, 'all'))
    await settle()
    expect(gaps('long.ts')).toEqual([])
    expect(lineOf('let v60 = 60')).toBeDefined()
    expect(svc.wholes.length).toBe(1)
  })

  it('a gap over 200 lines: "show 20" from either end as well, each keeping the rest hidden, counted', async () => {
    await reading()
    const gap = () => gaps('wide.txt')[0]!
    expect(gap().getAttribute('data-hidden')).toBe('471')
    expect([button(gap(), 'top').getAttribute('aria-label'), button(gap(), 'bottom').getAttribute('aria-label')]).toEqual(['Show the next 20 lines', 'Show the 20 lines before'])
    await click(button(gap(), 'top'))
    await settle()
    expect(gap().getAttribute('data-hidden')).toBe('451')
    expect([lineOf('6'), lineOf('25'), lineOf('26')].map(l => l !== undefined)).toEqual([true, true, false])
    await click(button(gap(), 'bottom'))
    expect(gap().getAttribute('data-hidden')).toBe('431')
    expect([lineOf('457'), lineOf('476'), lineOf('456')].map(l => l !== undefined)).toEqual([true, true, false])
    expect(svc.wholes.length).toBe(1)
  })

  it('"whole file" on the head: every line, the changes where they are, no gap; "changes" gives back what was shown', async () => {
    await reading()
    const head = () => fileRows('long.ts')[0]!
    expect(head().querySelector('[data-whole="false"]')!.getAttribute('aria-pressed')).toBe('true')
    await click(head().querySelector('[data-whole="true"]')!)
    await settle()
    expect(fileRows('long.ts').filter(r => r.hasAttribute('data-line')).length).toBe(63)
    expect(gaps('long.ts')).toEqual([])
    await click(head().querySelector('[data-whole="false"]')!)
    expect(gaps('long.ts').map(g => g.getAttribute('data-gap'))).toEqual(['1', '2'])
    // An added file is its whole already: no choice on its head.
    expect(fileRows('big.txt')[0]!.querySelector('[data-whole]')).toBeNull()
  })

  it('a changed line paired with its removed one: the words that differ are marked, as text', async () => {
    await reading()
    const words = (text: string) => [...lineOf(text)!.querySelectorAll('[data-word]')].map(w => w.textContent).join('')
    expect([words('let v2 = 2 // now'), words('let v2 = 2')]).toEqual([' // now', ''])
    expect(lineOf('let v2 = 2 // now')!.children[1]!.textContent).toBe('let v2 = 2 // now')
  })

  it('a line is its text, not coloured (decided 2026-12-11): one text node, no span, between hunks too', async () => {
    await reading()
    await settle()
    const plain = (text: string) => {
      const code = lineOf(text)!.children[1]!
      return code.querySelectorAll('span').length === 0 && [...code.childNodes].every(n => n.nodeType === Node.TEXT_NODE)
    }
    expect(plain('let v1 = 1')).toBe(true)
    await act(async () => gaps('long.ts')[0]!.querySelector<HTMLButtonElement>('[data-show="all"]')!.click())
    await settle()
    expect(plain('let v6 = 6')).toBe(true)
  })

  it('a file whose lines are not all text is not shown whole, and says so where its lines would be', async () => {
    await reading()
    await click(button(gaps('latin.txt')[0]!, 'all'))
    await settle()
    expect(gaps('latin.txt').map(g => g.textContent)).toEqual(['Not all text: not shown whole.'])
  })

  it('a pick spans a hunk and the lines shown below it, and stays on its lines when more is shown or the file is shown whole', async () => {
    box.open(() => {})
    await reading()
    await click(button(gaps('long.ts')[0]!, 'all'))
    await settle()
    const press = (text: string, shift = false) =>
      act(async () => void lineOf(text)!.querySelector('[data-gutter]')!.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, button: 0, shiftKey: shift })))
    await press('let v4 = 4')
    await press('let v8 = 8', true)
    const picked = () => $$('[data-picked]').map(l => l.children[1]!.textContent)
    const five = ['let v4 = 4', 'let v5 = 5', 'let v6 = 6', 'let v7 = 7', 'let v8 = 8']
    expect(picked()).toEqual(five)
    await click(button(gaps('long.ts')[0]!, 'all'))
    expect(picked()).toEqual(five)
    await click(fileRows('long.ts')[0]!.querySelector('[data-whole="true"]')!)
    expect(picked()).toEqual(five)
  })

  it('a whole read that fails: its refusal in place and "read again", which reads it again', async () => {
    await reading()
    svc.whole = () => Promise.reject(new Refused(404, { kind: 'missing', code: 'diff.not_changed', params: { path: 'long.ts' }, message: 'not changed' }))
    await click(button(gaps('long.ts')[0]!, 'all'))
    await settle()
    const failed = gaps('long.ts')[0]!
    expect(failed.getAttribute('role')).toBe('alert')
    expect(failed.textContent).toBe('That file is not one of this reading’s changed files.read again')
    svc.whole = a => Promise.resolve({ file: WHOLE_FILES.whole[a.path as keyof typeof WHOLE_FILES.whole] })
    await click(failed.querySelector('button')!)
    await settle()
    expect(svc.wholes.length).toBe(2)
    expect(lineOf('let v6 = 6')).toBeDefined()
  })
})
