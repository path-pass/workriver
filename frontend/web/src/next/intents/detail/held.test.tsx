// The answers that can still be taken back, in the strip at the page's foot (page.md 5.4).
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { Live } from '../../api/live'
import { LiveContext } from '../../api/useLive'
import { AnswersContext, HOLD_MS, useAnswers, type Answers } from './answers'
import { HeldAnswers } from './Held'

const sent = vi.hoisted(() => [] as string[])
vi.mock('../../api/conversation', () => ({ answerGate: (task: string) => { sent.push(task); return new Promise(() => {}) } }))

let host: HTMLDivElement, root: Root, answers: Answers
const live = new Live({ hidden: () => false }, () => 0)
function Page({ open }: { open?: string }) {
  answers = useAnswers()
  return <AnswersContext.Provider value={answers}><HeldAnswers open={open} /></AnswersContext.Provider>
}
const draw = (open?: string) => act(async () => root.render(<LiveContext.Provider value={live}><Page open={open} /></LiveContext.Provider>))
const pass = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms) })
const answer = (task: string, title: string, words: string, note = '') => act(async () => {
  const draft = { result: 'done' as const, note, files: [] }
  answers.drafts.set(task, draft)
  answers.submit(task, 'i1', draft, [], { title, words })
})
const rows = () => [...host.querySelectorAll('[data-held]')]
const undo = (k: number) => rows()[k]!.querySelector('button')!

beforeEach(async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  vi.useFakeTimers()
  sent.splice(0)
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  await draw()
})
afterEach(() => { act(() => root.unmount()); host.remove(); vi.useRealTimers(); vi.unstubAllGlobals() })

it('two at once: each by its title and its answer, each goes at its own time', async () => {
  await answer('a', 'Scan\u202eor type?', 'Scan it', 'Tell me too')
  await pass(1000)
  const first = rows()[0]
  await answer('b', 'Merge it', 'Yes')
  expect(rows().map(r => [...r.querySelectorAll('span')].map(s => s.textContent))).toEqual([['Scan⟨U+202E⟩or type?', 'Scan it · Tell me too'], ['Merge it', 'Yes']])
  expect(undo(0).getAttribute('aria-label')).toBe('Undo: Scan⟨U+202E⟩or type?')
  // Said once, as it comes: what is there already is not said again.
  expect(rows()[0]).toBe(first)
  expect(first!.closest('[aria-live="polite"]')!.hasAttribute('aria-atomic')).toBe(false)
  await pass(HOLD_MS - 1000)
  expect([sent, rows().map(r => r.textContent!.slice(0, 8))]).toEqual([['a'], ['Merge it']])
  await pass(1000)
  expect([sent, rows()]).toEqual([['a', 'b'], []])
})

it('either can be taken back, and the other goes on; what was written is whole, and the keyboard stays in the strip', async () => {
  await answer('a', 'Scan or type?', 'Scan it', 'Tell me too')
  await answer('b', 'Merge it', 'Yes')
  undo(0).focus()
  await act(async () => undo(0).click())
  expect(rows().map(r => r.textContent)).toEqual(['Merge itYesUndo'])
  expect(answers.drafts.get('a')).toEqual({ result: 'done', note: 'Tell me too', files: [] })
  expect(host.contains(document.activeElement)).toBe(true)
  await pass(HOLD_MS)
  expect(sent).toEqual(['b'])
})

it('the one whose page is open is not there: it has its own "Undo"; it comes as the page goes on', async () => {
  await draw('a')
  await answer('a', 'Scan or type?', 'Scan it')
  expect(rows()).toHaveLength(0)
  await draw('b')
  expect(rows()).toHaveLength(1)
})
