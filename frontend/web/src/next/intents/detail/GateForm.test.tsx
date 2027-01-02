// A gate's answer in its panel: what is written is kept until the service has accepted it (the
// result, the option, the note, the files), the seconds it can be taken back, and what the record then says.
// Of the present page's work/GateForm.test.tsx, but for its itemised findings and
// the conclusion of a discussion, which the new record does not have.
import { act, StrictMode, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { en as app } from '@/i18n/en'
import intents from '@/i18n/next/intents/en'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Refused, Unreachable } from '../../api/client'
import { Live } from '../../api/live'
import { LiveContext } from '../../api/useLive'
import type { Agent, GateIn } from '../../api/wire'
import { RefsContext } from '../../chat/refs'
import { AnswersContext, HOLD_MS, useAnswers, type Answers } from './answers'
import { GateDraftsContext } from './drafts'
import { GateOutput } from './GateForm'
import type { Answer, Task, Unit } from './types'

type Sent = [task: string, v: GateIn, files: File[]]
const svc = vi.hoisted(() => ({ sent: [] as unknown[][], answer: (): Promise<unknown> => Promise.resolve({}), read: (): Promise<unknown> => Promise.resolve({}), reads: 0 }))
vi.mock('../../api/conversation', () => ({ answerGate: (...a: unknown[]) => { svc.sent.push(a); return svc.answer() } }))
vi.mock('../../api/calls', () => ({ taskWhole: () => { svc.reads++; return svc.read() } }))
vi.mock('../../app/route', () => ({ go: () => {}, goToTask: () => {} }))
const posts = () => svc.sent as Sent[]

const gateOf = (o: Partial<Task> = {}, answers: Answer[] = []): Task => ({ id: 'g1', kind: 'gate', its: { kind: 'gate', subkind: 'test' }, state: 'waiting', name: 'i14#8', title: 'Try it', agent: null, after: [], input: { text: 'Open it', causes: [], notes: [], given: [] }, output: { evidence: [], answers }, ...o })
const gate = gateOf()
const unit: Unit = { id: 'i1', project: 'p', tasks: [gate], read: true, late: {} }
const accepted = (id = 'a1') => ({ answer: { id, progress: 'confirmed' }, task: {} })
/** The gate as the service reads it (`GET /api/tasks/{id}`), with these answers. */
const whole = (...answers: unknown[]) => ({ task: { state: 'waiting', answers } })
const ended = (state: 'answered' | 'dropped', ...answers: unknown[]) => ({ task: { state, answers } })
const W = intents

let root: Root
let el: HTMLDivElement
let live: Live
let hidden = false
beforeAll(async () => void (await import('@/content/Markdown')))
beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  vi.useFakeTimers()
  vi.spyOn(console, 'warn').mockImplementation(() => {})
  svc.sent.splice(0)
  svc.answer = async () => accepted()
  svc.read = async () => whole()
  svc.reads = 0
  hidden = false
  agents = new Map()
  live = new Live({ hidden: () => hidden }, () => 0)
  live.first()
  el = document.createElement('div')
  document.body.append(el)
  root = createRoot(el)
})
afterEach(() => { act(() => root.unmount()); el.remove(); vi.useRealTimers(); vi.restoreAllMocks(); vi.unstubAllGlobals() })

/** The page's part that outlives the panel. */
let held: Answers
function Page({ children }: { children: ReactNode }) {
  const answers = (held = useAnswers())
  return <AnswersContext.Provider value={answers}><GateDraftsContext.Provider value={answers.drafts}>{children}</GateDraftsContext.Provider></AnswersContext.Provider>
}
/** The agents as read; none until a case gives them. */
let agents: ReadonlyMap<string, Agent> | undefined
const page = (node: ReactNode) => <LiveContext.Provider value={live}><TooltipProvider><RefsContext.Provider value={{ project: 'p', names: {}, agents }}><Page>{node}</Page></RefsContext.Provider></TooltipProvider></LiveContext.Provider>
const show = (node: ReactNode) => act(async () => root.render(page(node)))
const open = (g: Task = gate) => show(<GateOutput key={g.id} unit={unit} gate={g} />)
const away = () => show(<span>Another task</span>)
const typeText = (value: string) => act(() => {
  const field = el.querySelector('textarea')!
  Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(field, value)
  field.dispatchEvent(new Event('input', { bubbles: true }))
})
const button = (label: string) => [...el.querySelectorAll('button')].find(b => b.textContent === label)
const click = (label: string) => act(async () => button(label)!.click())
const pass = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms) })
const file = (name: string, type = 'image/png', bytes = 'picture') => new File([bytes], name, { type })
const choose = (...files: File[]) => {
  const input = el.querySelector<HTMLInputElement>('input[type=file]')!
  Object.defineProperty(input, 'files', { value: files, configurable: true })
  return act(async () => { input.dispatchEvent(new Event('change', { bubbles: true })) })
}
const files = () => [...el.querySelectorAll('[aria-label^="Remove "]')].map(b => b.getAttribute('aria-label')!.slice('Remove '.length))
const form = () => el.querySelector('[data-gate-form]')
const radios = () => [...el.querySelectorAll<HTMLButtonElement>('[data-gate-form] [role=radio]')]
/** A row's own words, without what it asks of the note. */
const words = (r: Element) => [...r.closest('label')!.children].find(c => c.tagName === 'SPAN')!.textContent!
const rows = () => radios().map(words)
const pick = (row: string) => act(async () => radios().find(r => words(r).startsWith(row))!.click())
const picked = () => radios().filter(r => r.getAttribute('aria-checked') === 'true').map(words)[0]
const marked = () => radios().filter(r => r.getAttribute('aria-invalid') === 'true').length
const sender = () => form()!.querySelector<HTMLButtonElement>('button[type=submit]')!
const send = () => act(async () => sender().click())
/** A key pressed on `on`; whether the browser still does what it does by itself. */
const key = async (on: Element, k: string, more: KeyboardEventInit = {}) => {
  const e = new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...more })
  await act(async () => void on.dispatchEvent(e))
  return !e.defaultPrevented
}
const alert = () => el.querySelector('[role=alert]')?.textContent
const note = () => el.querySelector('textarea')?.value

it.each<[string, () => Task, string, string]>([
  ['a test', () => gateOf(), 'OK', 'OK'],
  ['a merge', () => gateOf({ its: { kind: 'gate', subkind: 'merge' } }), 'Yes', 'Yes'],
  ['an option', () => question(), 'Long', 'Long'],
  ['none of the options', () => question(), 'None of these', 'None of these'],
  ['a problem', () => question(), 'Problem', 'Problem'],
])('the strip gets the title and the words of what was picked: %s', async (_, of, row, words) => {
  await open(of())
  await pick(row)
  typeText('And so on')
  await send()
  expect(held.sent.g1).toMatchObject({ title: 'Try it', words, note: 'And so on', delivery: { step: 'pending' } })
})

describe('an unsent gate draft', () => {
  // Its intent ended elsewhere: an answer is always refused then, so none can be written or sent; what was written is there.
  const over = (g: Task = gate) => show(<GateOutput key={g.id} unit={{ ...unit, abandoned: true }} gate={g} />)
  const pasted = () => act(async () => {
    const e = new Event('drop', { bubbles: true, cancelable: true })
    Object.assign(e, { dataTransfer: { files: [file('late.png')] } })
    form()!.dispatchEvent(e)
  })
  it.each([['open as it ended', false], ['opened after', true]])('in an abandoned intent, %s: to be read, copied or discarded, and no more', async (_, remount) => {
    await open()
    await pick(W.gate.needsChanges)
    typeText('It is blank')
    await choose(file('blank.png'))
    const mine = el.querySelector('textarea')!
    mine.focus()
    if (remount) await away()
    await over()
    if (!remount) expect([el.querySelector('textarea') === mine, document.activeElement === mine]).toEqual([true, true])
    expect(el.querySelector('[data-late="intent"]')!.textContent).toBe('The intent has ended: this cannot be sent')
    expect([picked(), note(), files(), el.querySelector('textarea')!.readOnly]).toEqual([W.gate.needsChanges, 'It is blank', ['blank.png'], true])
    const left = [...form()!.querySelectorAll('button')].filter(b => !b.disabled && !b.closest('.invisible') && !b.dataset.file).map(b => b.textContent)
    expect(left).toEqual(['Copy the text', 'Discard'])
    typeText('More')
    await pasted()
    await act(async () => form()!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })))
    await pass(HOLD_MS)
    expect(posts()).toEqual([])
    await away()
    await over()
    expect([note(), files()]).toEqual(['It is blank', ['blank.png']])
    await click('Discard')
    expect([form(), el.textContent!.includes('The intent has ended')]).toEqual([null, true])
  })

  it('keeps typing local and sends the latest text', async () => {
    const reads = vi.fn()
    const watched = { ...gate, get id() { reads(); return gate.id } }
    await open(watched)
    await pick(W.gate.ok)
    typeText('Saw it')
    reads.mockClear()
    typeText('Saw it again')
    expect(reads.mock.calls.length, 'the form is not drawn for a keystroke').toBe(0)
    await send()
    await pass(HOLD_MS)
    expect(posts()).toEqual([['g1', { result: 'done', text: 'Saw it again' }, []]])
  })

  it('keeps each gate’s result, note and files when its panel closes, until the answer is accepted', async () => {
    await open()
    await pick(W.gate.needsChanges)
    typeText('It is blank')
    await choose(file('blank.png'), file('log.txt', 'text/plain'))
    await open(gateOf({ id: 'g2' }))
    expect([picked(), note(), files()]).toEqual([undefined, '', []])
    typeText('Another gate')
    await away()
    await open()
    expect([picked(), note()]).toEqual([W.gate.needsChanges, 'It is blank'])
    expect(files().sort()).toEqual(['blank.png', 'log.txt'])
    await send()
    await pass(HOLD_MS)
    expect(posts()[0]!.slice(0, 2)).toEqual(['g1', { result: 'problem', text: 'It is blank' }])
    expect(posts()[0]![2].map(f => f.name)).toEqual(['blank.png', 'log.txt'])
    await open(gateOf({ id: 'g2' }))
    expect(note()).toBe('Another gate')
  })

  it.each(['done', 'dropped'] as const)('the gate %s elsewhere: it stays under the answer that stands, to be read, copied or discarded, and no more', async state => {
    const over = gateOf({ state }, [{ id: 'a9', result: 'done', at: '2026-11-21T10:00:00Z', files: [] }])
    await open()
    await pick(W.gate.needsChanges)
    typeText('mine')
    await choose(file('mine.png'))
    const field = el.querySelector('textarea')!
    field.focus()
    await open(over)
    expect([el.querySelector('textarea') === field, document.activeElement === field]).toEqual([true, true])
    const stays = () => {
      expect([picked(), note(), files(), el.querySelector('textarea')!.readOnly]).toEqual([W.gate.needsChanges, 'mine', ['mine.png'], true])
      expect(el.querySelector('[data-answer="confirmed"]')!.compareDocumentPosition(form()!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
      expect([...form()!.querySelectorAll('button')].filter(b => !b.disabled && !b.closest('.invisible') && !b.dataset.file).map(b => b.textContent)).toEqual(['Copy the text', 'Discard'])
    }
    stays()
    await away()
    await open(over)
    stays()
    await act(async () => form()!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })))
    await pass(HOLD_MS)
    expect(posts()).toEqual([])
    await click('Discard')
    expect([form(), held.drafts.has('g1'), el.querySelectorAll('[data-answer]').length]).toEqual([null, false, 1])
    await away()
    await open(over)
    expect(form()).toBeNull()
  })

  it('opened and nothing written, or all of it taken out again: nothing is left under the answer', async () => {
    await open()
    typeText('x')
    typeText('')
    await open(gateOf({ state: 'done' }))
    expect(form()).toBeNull()
  })

  it('takes files pasted, dropped and picked, of any kind, each with its way out', async () => {
    await open()
    const give = (type: string, key: string, on: Element) => act(async () => {
      const e = new Event(type, { bubbles: true, cancelable: true })
      Object.defineProperty(e, key, { value: { files: [file(`${type}.png`)], types: ['Files'] } })
      on.dispatchEvent(e)
      expect(e.defaultPrevented).toBe(true)
    })
    await give('paste', 'clipboardData', el.querySelector('textarea')!)
    await give('drop', 'dataTransfer', form()!)
    await choose(file('trace.har', 'application/x-har'))
    expect(files().sort()).toEqual(['drop.png', 'paste.png', 'trace.har'])
    await act(async () => el.querySelector<HTMLButtonElement>('[aria-label="Remove drop.png"]')!.click())
    expect(files().sort()).toEqual(['paste.png', 'trace.har'])
  })

  it('says which limit the files are over, and sends nothing', async () => {
    await open()
    await choose(...Array.from({ length: 21 }, (_, k) => file(`${k}.png`)))
    await pick(W.gate.ok)
    await send()
    expect(el.querySelector('[data-problem="tooMany"]')?.textContent).toContain('20')
    await pass(HOLD_MS)
    expect(posts()).toEqual([])
  })
})

describe('a problem', () => {
  it.each([
    ['test', 'OK', 'Needs changes', 'For “Needs changes”, describe what to change in the note.'],
    ['decide', 'OK', 'Needs changes', 'For “Needs changes”, describe what to change in the note.'],
    ['deploy', 'Done', 'Problem', 'A problem needs a note saying what is wrong.'],
  ])('%s: the second result needs a note and is recorded as a problem', async (subkind, yes, no, hint) => {
    await open(gateOf({ its: { kind: 'gate', subkind } }))
    expect(rows()).toEqual([yes, no])
    await pick(no)
    await send()
    await pass(HOLD_MS)
    expect(el.querySelector('[role=alert]')?.textContent).toBe(hint)
    expect(posts()).toEqual([])
    typeText('Change two colours')
    await send()
    expect(el.querySelector('[data-answer="here"]')?.textContent).toContain(no)
    await pass(HOLD_MS)
    expect(posts()).toEqual([['g1', { result: 'problem', text: 'Change two colours' }, []]])
  })

  it('needs the note: files alone, or only invisible marks, do not say what failed', async () => {
    await open()
    await pick(W.gate.needsChanges)
    expect(el.querySelector('textarea')!.getAttribute('aria-required')).toBe('true')
    await choose(file('a.png'))
    await send()
    expect(el.querySelector('[role=alert]')?.textContent).toBe(W.gate.needChangesNote)
    for (const nothing of ['\u200b\n\u202e', '\u2060', ' \u2063\n', '\u061c\u180e', '\u{e0041}']) {
      typeText('x')
      typeText(nothing)
      await send()
      expect(el.querySelector('[role=alert]')?.textContent, JSON.stringify(nothing)).toBe(W.gate.needChangesNote)
    }
    // With words between the marks it goes as the teamlead gets it.
    typeText('It \u2060is\u2063 blank')
    await send()
    expect(el.querySelector('[role=alert]')).toBeNull()
    await pass(HOLD_MS)
    expect(posts().map(p => p[1])).toEqual([{ result: 'problem', text: 'It is blank' }])
  })
})

describe('a merge gate', () => {
  it.each([['Yes', 'The user agreed to merge'], ['No', 'The user did not agree to merge']])('answered %s: on its way it says so, also in the copied message, and never that work is done or a problem', async (word, says) => {
    const copied: string[] = []
    vi.stubGlobal('navigator', { clipboard: { writeText: async (s: string) => void copied.push(s) } })
    await open(gateOf({ its: { kind: 'gate', subkind: 'merge' }, input: { ...gate.input, sha: 'abc', merge: { branch: 'feat/x', base: 'main', repository: 'app', dropped: false, shows: { implementations: [], reviews: [], findings: { open: 0, accepted: 0, rejected: 0, deferred: 0, unhandled: 0 } } } } }))
    await pick(word)
    typeText('after the release')
    await send()
    expect(el.querySelector('[data-answer="here"]')!.textContent).toMatch(new RegExp(`^${word} · `))
    await click(W.deliver.copy)
    expect(copied).toEqual([`${says} abc.\n\nThe user's note:\nafter the release`])
    await pass(HOLD_MS)
    expect(posts()).toEqual([['g1', word === 'Yes' ? { result: 'done', text: 'after the release' } : { result: 'problem', text: 'after the release' }, []]])
  })
})

describe('the seconds an answer can be taken back', () => {
  it('nothing is sent before them; taken back, nothing was, and the form is there with all of it', async () => {
    await open()
    await pick(W.gate.needsChanges)
    typeText('It is blank')
    await choose(file('blank.png'))
    await send()
    expect(form()).toBeNull()
    expect(el.querySelector('[data-answer="here"]')!.textContent).toContain('It is blank')
    expect(el.querySelector('[data-sent="pending"]')!.textContent).toContain(W.deliver.pending)
    expect(button(W.deliver.copy)).toBeDefined()
    await pass(HOLD_MS - 1)
    expect(posts()).toEqual([])
    await click(W.deliver.undo)
    await pass(HOLD_MS * 2)
    expect(posts()).toEqual([])
    expect([picked(), note(), files()]).toEqual([W.gate.needsChanges, 'It is blank', ['blank.png']])
    // Sent again after it: one answer.
    await send()
    await pass(HOLD_MS)
    expect(posts()).toHaveLength(1)
  })

  it('go on when the panel closes, and can still be taken back when it opens again', async () => {
    await open()
    await pick(W.gate.ok)
    await send()
    await away()
    await open()
    expect(button(W.deliver.undo)).toBeDefined()
    await away()
    await pass(HOLD_MS)
    expect(posts()).toHaveLength(1)
  })

  it('an answer that has gone offers no undo, and the form stays away until the read has it', async () => {
    let answered: (v: unknown) => void = () => {}
    svc.answer = () => new Promise(r => { answered = r })
    await open()
    await pick(W.gate.ok)
    await send()
    await pass(HOLD_MS)
    expect(el.querySelector('[data-sent="sending"]')).not.toBeNull()
    expect(button(W.deliver.undo)).toBeUndefined()
    await act(async () => answered(accepted()))
    expect(el.querySelector('[data-sent="recorded"]')!.textContent).toContain(W.deliver.recorded)
    // A read from before the answer changes nothing.
    await open(gateOf())
    expect(form()).toBeNull()
    await open(gateOf({ state: 'done' }, [{ id: 'a1', result: 'done', at: '2026-11-21T10:00:00Z', files: [] }]))
    expect(el.querySelectorAll('[data-answer]')).toHaveLength(1)
    expect(el.querySelector('[data-answer="confirmed"]')).not.toBeNull()
    expect(el.querySelector('[data-sent]')).toBeNull()
  })

  it('a page that closes in them has sent nothing', async () => {
    await open()
    await pick(W.gate.ok)
    await send()
    await act(async () => root.render(null))
    await pass(HOLD_MS * 2)
    expect(posts()).toEqual([])
  })

  it('are not cut short by effects that run twice', async () => {
    await act(async () => root.render(<StrictMode>{page(<GateOutput unit={unit} gate={gate} />)}</StrictMode>))
    await pick(W.gate.ok)
    await send()
    await pass(HOLD_MS)
    expect(posts()).toHaveLength(1)
  })
})

describe('an answer the service did not take', () => {
  it('reopens the form with what was sent, files too, under the failed line and why; the same goes again', async () => {
    svc.answer = () => Promise.reject(new Refused(422, { kind: 'invalid', code: 'inputs.problem_without_text', params: {}, message: 'no' }))
    await open()
    await pick(W.gate.needsChanges)
    typeText('Keep this')
    await choose(file('retry.png'))
    await send()
    await pass(HOLD_MS)
    await away()
    await open()
    expect([picked(), note(), files()]).toEqual([W.gate.needsChanges, 'Keep this', ['retry.png']])
    expect(form()!.textContent).toContain(W.deliver.failed)
    expect(form()!.querySelector('[role=alert]')).not.toBeNull()
    svc.answer = async () => accepted()
    await send()
    await pass(HOLD_MS)
    expect(posts()[1]).toEqual(posts()[0])
  })

  it('shows the record of a gate that ended over this page’s failed attempt', async () => {
    svc.answer = () => Promise.reject(new Unreachable('lost'))
    await open()
    typeText('Mine')
    await pick(W.gate.ok)
    await send()
    await pass(HOLD_MS)
    await open(gateOf({ state: 'done' }, [{ id: 'a9', result: 'done', at: '2026-11-21T10:00:00Z', files: [] }]))
    expect(el.textContent).not.toContain(W.deliver.failed)
    expect([el.querySelectorAll('[data-answer]').length, note()]).toEqual([1, 'Mine'])
  })
})

describe('an answer no reply came back for', () => {
  const lost = async () => {
    svc.answer = () => Promise.reject(new Unreachable('lost'))
    await open()
    await pick(W.gate.needsChanges)
    typeText('It is blank')
    await choose(file('blank.png'))
    await send()
    await pass(HOLD_MS)
  }
  const line = () => el.querySelector('[data-sent]')?.textContent ?? ''

  it('is said to be on its way while it is, and not as one not sent yet', async () => {
    svc.answer = () => new Promise(() => {})
    await open()
    await pick(W.gate.ok)
    await send()
    await pass(HOLD_MS)
    expect(line()).toContain(W.deliver.sending)
    expect(line()).not.toContain(W.deliver.pending)
  })

  /** What the page knows of its own answer once the gate is read as over: nothing it says of it, and what was sent is there, files too. */
  const over = () => {
    expect(held.sent.g1!.delivery.step).toBe('over')
    expect([el.querySelector('[data-sent]'), el.querySelector('[data-answer="here"]')]).toEqual([null, null])
    expect([picked(), note(), files(), el.querySelector('textarea')!.readOnly, button('Discard') !== undefined]).toEqual([W.gate.needsChanges, 'It is blank', ['blank.png'], true, true])
    expect([held.sent.g1!.files, posts().length]).toEqual([[], 1])
  }

  it.each([
    ['answered with the same words, whosever they are', ended('answered', { id: 'a1', result: 'problem', text: 'It is blank', progress: 'confirmed' })],
    ['answered otherwise in another tab', ended('answered', { id: 'a9', result: 'done', text: null, progress: 'confirmed' })],
    ['dropped', ended('dropped')],
  ])('the gate read after it is %s: no other is offered and nothing is claimed of this one, while the panel still reads it waiting', async (_, read) => {
    svc.read = async () => read
    await lost()
    over()
    await away()
    await open()
    over()
    await pass(60_000)
    expect(svc.reads, 'nothing reads on').toBe(1)
  })

  it('while the gate cannot be read either, neither is claimed and no other is offered; then it is told', async () => {
    svc.read = () => Promise.reject(new Unreachable('down'))
    await lost()
    expect(line()).toContain(W.deliver.unknown)
    expect(form()).toBeNull()
    expect(button(W.deliver.undo)).toBeUndefined()
    await pass(2000)
    expect(svc.reads).toBeGreaterThan(1)
    expect(line()).toContain(W.deliver.unknown)
    svc.read = async () => ended('answered', { id: 'a1', result: 'problem', text: 'It is blank', progress: 'confirmed' })
    await pass(5000)
    over()
    const reads = svc.reads
    await pass(60_000)
    expect(svc.reads, 'no read runs on').toBe(reads)
  })

  it('a hidden tab reads nothing, its next read already due or not; shown, it reads once and tells', async () => {
    svc.read = () => Promise.reject(new Unreachable('down'))
    await lost()
    const reads = svc.reads
    hidden = true
    await pass(60_000)
    expect(svc.reads).toBe(reads)
    expect(line()).toContain(W.deliver.unknown)
    svc.read = async () => whole()
    hidden = false
    await act(async () => live.shown())
    await pass(0)
    expect(svc.reads).toBe(reads + 1)
    expect(form()!.textContent).toContain(W.deliver.lost)
    expect([note(), files()]).toEqual(['It is blank', ['blank.png']])
  })

  it.each([403, 404])('a refused read (%i) is shown and not made again by itself; the draft stays; "try again" reads', async status => {
    svc.read = () => Promise.reject(new Refused(status, { kind: 'forbidden', code: 'x', params: {}, message: 'no' }))
    await lost()
    await pass(60_000)
    expect(svc.reads).toBe(1)
    expect(line()).toContain(W.deliver.unread)
    expect(form(), 'it may be recorded').toBeNull()
    expect(held.drafts.get('g1')).toMatchObject({ result: 'problem', note: 'It is blank' })
    svc.read = async () => whole()
    await click('Try again')
    expect(svc.reads).toBe(2)
    expect(form()!.textContent).toContain(W.deliver.lost)
    expect([picked(), note(), files()]).toEqual([W.gate.needsChanges, 'It is blank', ['blank.png']])
  })

  it('and none of it recorded: that is said, not that it was refused, and the form is back with all of it', async () => {
    // The same answer, refused, was there before this one: it is not this one.
    const before = { id: 'a0', result: 'problem' as const, note: 'It is blank', at: '2026-11-21T09:00:00Z', files: [], refused: 'intent_abandoned' as const }
    svc.answer = () => Promise.reject(new Refused(500, { kind: 'broken', code: 'http.500', params: {}, message: 'fault' }))
    svc.read = async () => whole({ id: 'a0', result: 'problem', text: 'It is blank', progress: 'not_accepted' })
    await open(gateOf({}, [before]))
    await pick(W.gate.needsChanges)
    typeText('It is blank')
    await choose(file('blank.png'))
    await send()
    await pass(HOLD_MS)
    expect(form()!.textContent).toContain(W.deliver.lost)
    expect(form()!.textContent).not.toContain(W.deliver.failed)
    expect([picked(), note(), files()]).toEqual([W.gate.needsChanges, 'It is blank', ['blank.png']])
  })
})

const choice = { surface: { version: '1.0', createSurface: { components: [{}, { component: 'ChoicePicker', options: [{ value: 'short', label: 'Short' }, { value: 'long', label: 'Long' }] }] } }, needs_note: ['long'] }
const question = (o: Partial<Task> = {}, answers: Answer[] = []) => gateOf({ its: { kind: 'gate', subkind: 'decide', choice: true }, input: { text: '', causes: [], notes: [], given: [], choice }, ...o }, answers)

describe('a gate with options', () => {
  const option = (value: string) => act(async () => el.querySelector<HTMLButtonElement>(`[data-slot=radio-group-item][value="${value}"]`)!.click())

  it('keeps each gate’s note and picked option until the answer is accepted', async () => {
    await open(question())
    await option('long')
    typeText('Run the longer check')
    await open(question({ id: 'g2' }))
    expect([picked(), note()]).toEqual([undefined, ''])
    typeText('Another gate')
    await open(question())
    expect([picked(), note()]).toEqual(['Long', 'Run the longer check'])
    await send()
    await pass(HOLD_MS)
    expect(posts()).toEqual([['g1', { result: 'answered', option: 'long', text: 'Run the longer check' }, []]])
    await open(question({ id: 'g2' }))
    expect(note()).toBe('Another gate')
  })

  it.each([['open as it ended', false], ['opened after', true]])('in an abandoned intent, %s: the option picked and the note are read, not changed or sent', async (_, remount) => {
    const over = () => show(<GateOutput key="g1" unit={{ ...unit, abandoned: true }} gate={question()} />)
    await open(question())
    await option('long')
    typeText('Because')
    if (remount) await away()
    await over()
    await option('short')
    expect([picked(), note(), el.querySelector('textarea')!.readOnly]).toEqual(['Long', 'Because', true])
    expect(el.querySelector('[data-late="intent"]')).not.toBeNull()
    await send()
    await pass(HOLD_MS)
    expect(posts()).toEqual([])
    await click('Discard')
    expect(form()).toBeNull()
  })

  it('the field offers a note until a pick needs one; without options it has its own words', async () => {
    const says = () => { const f = el.querySelector('textarea')!; return [f.placeholder, f.getAttribute('aria-label')] }
    const twice = (w: string) => [w, w]
    await open(question())
    expect(says()).toEqual(twice('Add a note'))
    await option('long')
    expect(says()).toEqual(twice(app.choice.noteNeeded))
    await option('short')
    expect(says()).toEqual(twice('Add a note'))
    await open()
    expect(says()).toEqual(twice(W.gate.note))
  })

  // What each pick asks of the note, and what then goes out.
  it.each([
    ['nothing picked', undefined, '', undefined, undefined],
    ['an option', 'short', '', undefined, { result: 'answered', option: 'short', text: null }],
    ['an option, with a note', 'short', 'For now', undefined, { result: 'answered', option: 'short', text: 'For now' }],
    ['one that needs a note, without it', 'long', '', app.choice.needNote, undefined],
    ['one that needs a note, with marks that show nothing', 'long', '\u200b\n\u202e', app.choice.needNote, undefined],
    ['one that needs a note', 'long', 'Because', undefined, { result: 'answered', option: 'long', text: 'Because' }],
    ['Other, without a note', 'other', '', app.choice.otherNeedNote, undefined],
    ['Other, with marks that show nothing', 'other', '\u200b\n\u202e', app.choice.otherNeedNote, undefined],
    ['Other', 'other', 'Ask the reviewer first', undefined, { result: 'answered', option: 'other', text: 'Ask the reviewer first' }],
  ] as const)('%s', async (_, value, words, missing, sent) => {
    await open(question())
    if (value) await option(value)
    if (words) typeText(words)
    expect(sender().disabled).toBe(value === undefined)
    await send()
    expect(alert()).toBe(missing)
    await pass(HOLD_MS)
    expect(posts().map(p => p[1])).toEqual(sent ? [sent] : [])
  })

  it('ends with the page’s own two rows, apart by a line; "Problem" is a result: no option is picked with it, and an option of that id is another', async () => {
    const own = { surface: { version: '1.0', createSurface: { components: [{}, { component: 'ChoicePicker', options: [{ value: 'problem', label: 'Problem' }, { value: 'b', label: 'B' }] }] } } }
    await open(question({ input: { ...question().input, choice: own } }))
    expect(rows()).toEqual(['Problem', 'B', app.choice.other, W.gate.problem])
    expect(radios().map(r => r.closest('label')!.hasAttribute('data-apart'))).toEqual([false, false, true, false])
    expect(radios().slice(2).map(r => r.closest('label')!.textContent)).toEqual([app.choice.other + app.choice.otherHint, W.gate.problem + app.choice.problemHint])
    await option('problem')
    expect(radios().map(r => r.getAttribute('aria-checked'))).toEqual(['true', 'false', 'false', 'false'])
    await act(async () => radios()[3]!.click())
    expect(radios().map(r => r.getAttribute('aria-checked'))).toEqual(['false', 'false', 'false', 'true'])
    expect(el.querySelector('textarea')!.placeholder).toBe(app.choice.problemNote)
    await send()
    expect(alert()).toBe(app.choice.problemNeedNote)
    typeText('Neither can be done')
    await send()
    await click(W.deliver.undo)
    expect([radios()[3]!.getAttribute('aria-checked'), note()]).toEqual(['true', 'Neither can be done'])
    await send()
    await pass(HOLD_MS)
    expect(posts().map(p => p[1])).toEqual([{ result: 'problem', text: 'Neither can be done' }])
  })

  it('refused: the form is back with the option, the note and the files', async () => {
    svc.answer = () => Promise.reject(new Refused(422, { kind: 'invalid', code: 'inputs.not_an_option', params: {}, message: 'no' }))
    await open(question())
    await option('long')
    typeText('Keep this reason')
    await choose(file('retry.png'))
    await send()
    await pass(HOLD_MS)
    expect([picked(), note(), files()]).toEqual(['Long', 'Keep this reason', ['retry.png']])
    expect(form()!.textContent).toContain(W.deliver.failed)
  })

  // The reply is lost: only the same option with the same note is this answer.
  it.each([
    ['the same option', { option: 'short' }, true],
    ['another option', { option: 'long' }, false],
    ['no option', {}, false],
  ])('its reply lost, the record then holds %s', async (_, o, mine) => {
    svc.answer = () => Promise.reject(new Refused(500, { kind: 'broken', code: 'http.500', params: {}, message: 'fault' }))
    svc.read = async () => whole({ id: 'a1', result: 'answered', text: null, progress: 'not_accepted', ...o })
    await open(question())
    await option('short')
    await send()
    await pass(HOLD_MS)
    expect(form() === null).toBe(mine)
  })

  it('answered: the option by its words, Other as such, and the message the teamlead got', async () => {
    const copied: string[] = []
    vi.stubGlobal('navigator', { clipboard: { writeText: async (x: string) => void copied.push(x) } })
    await open(question({ state: 'done' }, [
      { id: 'a1', result: 'answered', picked: 'long', note: 'Because', at: '2026-11-21T10:00:00Z', files: [], told: 'The user answered gate g1, which asked about r1, with option `long`.\n\nBecause' },
      { id: 'a2', result: 'answered', picked: 'other', note: 'Ask first', at: '2026-11-21T10:01:00Z', files: [] },
    ]))
    const [first, second] = [...el.querySelectorAll('[data-answer]')].map(a => a.textContent)
    expect(first).toContain('Long')
    expect(second).toContain(app.choice.other)
    await act(async () => el.querySelector<HTMLButtonElement>(`[data-answer] button[aria-label="${W.deliver.copy}"], [data-answer] button`)!.click())
    expect(copied, 'as it was recorded').toEqual(['The user answered gate g1, which asked about r1, with option `long`.\n\nBecause'])
  })

  // Its options could still change then: the words an id has now may not be those the user picked.
  it.each([
    ['its id has other words now', 'long', 'not_waiting', 'long', 'Long'],
    ['its id is gone', 'gone', 'not_waiting', 'gone', undefined],
    ['Other is the page’s own word', 'other', 'not_waiting', app.choice.other, undefined],
    ['the options were frozen', 'long', 'already_answered', 'Long', undefined],
  ] as const)('a pick not accepted: %s', async (_, picked, refused, says, never) => {
    await open(question({}, [{ id: 'a1', result: 'answered', picked, at: '2026-11-21T10:00:00Z', files: [], refused }]))
    const said = el.querySelector('[data-answer] p')!.textContent!
    expect(said).toContain(says)
    if (never) expect(said).not.toContain(never)
  })

  // `--no-options` took the whole list away since: the read has none.
  it.each(['not_waiting', 'already_answered'] as const)('Other keeps the page’s word with no list left: %s', async refused => {
    await open(gateOf({}, [{ id: 'a1', result: 'answered', picked: 'other', note: 'Neither', at: '2026-11-21T10:00:00Z', files: [], refused }]))
    expect(el.querySelector('[data-answer] p')!.textContent).toContain(app.choice.other)
    expect(el.querySelector('[data-answer]')!.textContent).toContain('Neither')
  })

  it('needs a note that shows something: a joiner alone does not, one within an emoji stays', async () => {
    await open(question())
    await option('other')
    typeText('\u200d')
    await send()
    expect(alert()).toBeDefined()
    typeText('\u{1f469}\u200d\u{1f680}')
    await send()
    await pass(HOLD_MS)
    expect(posts().map(p => p[1])).toEqual([{ result: 'answered', option: 'other', text: '\u{1f469}\u200d\u{1f680}' }])
  })
})

describe('the one list', () => {
  const kinds: [string, Partial<Task>][] = [
    ['test', {}], ['decide', { its: { kind: 'gate', subkind: 'decide' } }], ['deploy', { its: { kind: 'gate', subkind: 'deploy' } }],
    ['merge', { its: { kind: 'gate', subkind: 'merge' } }], ['options', question()],
  ]
  it.each(kinds)('%s: nothing is picked in a fresh form, and neither the button nor the keys send it; words alone mark the choices', async (_, o) => {
    await open(gateOf(o))
    expect([picked(), marked(), sender().disabled]).toEqual([undefined, 0, true])
    const field = el.querySelector('textarea')!
    typeText('No, not this way')
    expect([marked(), alert()]).toEqual([radios().length, undefined])
    await key(field, 'Enter', { metaKey: true })
    await act(async () => form()!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })))
    await pass(HOLD_MS)
    expect([posts(), el.querySelector('[data-answer]')]).toEqual([[], null])
    typeText('')
    expect(marked()).toBe(0)
    typeText('No')
    await act(async () => radios()[0]!.click())
    expect([marked(), sender().disabled]).toEqual([0, false])
  })

  it('a needed note: picking alone moves no keyboard; pressed without it nothing is held, and the field has the ring, the line and the keyboard', async () => {
    await open(question())
    const field = el.querySelector('textarea')!
    const problem = radios().at(-1)!
    problem.focus()
    await act(async () => problem.click())
    expect([document.activeElement === problem, field.getAttribute('aria-invalid'), alert()]).toEqual([true, null, undefined])
    await send()
    expect([document.activeElement === field, field.getAttribute('aria-invalid'), field.parentElement === el.querySelector('[role=alert]')!.parentElement, alert()]).toEqual([true, 'true', true, app.choice.problemNeedNote])
    expect(el.querySelector('[data-answer]')).toBeNull()
    // A pick that needs one too asks in its own words; one that needs none asks nothing.
    await pick(app.choice.other)
    expect(alert()).toBe(app.choice.otherNeedNote)
    await pick('Short')
    expect([alert(), field.getAttribute('aria-invalid')]).toEqual([undefined, null])
    await pick('Long')
    expect(alert(), 'not before it is pressed').toBeUndefined()
    await send()
    typeText(' ')
    expect(alert(), 'a space is no text').toBe(app.choice.needNote)
    typeText('Because')
    expect([alert(), field.getAttribute('aria-invalid')]).toEqual([undefined, null])
    // Ended elsewhere, nothing is missing any more.
    typeText('')
    await send()
    await open(question({ state: 'done' }, [{ id: 'a9', result: 'answered', picked: 'short', at: '2026-11-21T10:00:00Z', files: [] }]))
    expect([picked(), alert(), field.getAttribute('aria-invalid')]).toEqual(['Long', undefined, null])
  })

  it('the keys answer from inside the form, once for one press; an input method’s do nothing', async () => {
    await open()
    await pick(W.gate.needsChanges)
    const field = el.querySelector('textarea')!
    for (const more of [{ isComposing: true, metaKey: true }, { metaKey: true, repeat: true }, {}]) await key(field, 'Enter', more)
    expect(alert()).toBeUndefined()
    await key(radios()[1]!, 'Enter', { ctrlKey: true })
    expect([alert(), document.activeElement === field]).toEqual([W.gate.needChangesNote, true])
    // Held down, the press that missed the note writes no empty lines into it.
    expect([await key(field, 'Enter', { repeat: true }), await key(field, 'Enter')]).toEqual([false, true])
    typeText('It is blank')
    expect(await key(field, 'Enter', { repeat: true }), 'a text of several lines').toBe(true)
    await key(field, 'Enter', { metaKey: true })
    expect(el.querySelector('[data-answer="here"]')).not.toBeNull()
    await pass(HOLD_MS)
    expect(posts()).toHaveLength(1)
  })

  it('when the form goes away under the keyboard, the keyboard stands at the answer; elsewhere it stays where it is', async () => {
    await open()
    await pick(W.gate.ok)
    sender().focus()
    await send()
    const answer = el.querySelector('[data-answer="here"]')!
    expect([form(), document.activeElement!.contains(answer), document.activeElement === document.body]).toEqual([null, true, false])
    button(W.deliver.undo)!.focus()
    await click(W.deliver.undo)
    expect(document.activeElement!.contains(form())).toBe(true)
    expect(document.activeElement).not.toBe(document.body)
    const outside = document.createElement('input')
    document.body.append(outside)
    outside.focus()
    await send()
    expect(document.activeElement).toBe(outside)
    outside.remove()
  })
})

describe('an answer recorded and not accepted', () => {
  // Read back with it, or written and that read failed: the same record.
  it.each([
    ['read back', { answer: { id: 'a1', progress: 'not_accepted' }, task: {} }],
    ['not read back', { written: { answer: { id: 'a1', progress: 'not_accepted' } }, not_read: { refused: {} } }],
  ])('%s: listed once with its receipt, and the form is there again as it was sent', async (_, answer) => {
    svc.answer = async () => answer
    await open()
    typeText('Mine')
    await choose(file('mine.png'))
    await pick(W.gate.ok)
    await send()
    await pass(HOLD_MS)
    expect(form(), 'until the read has it').toBeNull()
    const read = gateOf({}, [{ id: 'a1', result: 'done', note: 'Mine', at: '2026-11-21T10:00:00Z', files: [], refused: 'intent_abandoned' }])
    await open(read)
    expect(el.querySelectorAll('[data-answer]')).toHaveLength(1)
    expect([note(), files()]).toEqual(['Mine', ['mine.png']])
    await away()
    await open(read)
    expect([el.querySelectorAll('[data-answer]').length, note()]).toEqual([1, 'Mine'])
    expect(svc.reads, 'a receipt needs no other read').toBe(0)
  })

  it('on a gate another answer ended: what was sent stays under it, files too', async () => {
    svc.answer = async () => ({ answer: { id: 'a1', progress: 'not_accepted' }, task: {} })
    await open()
    typeText('Mine')
    await choose(file('mine.png'))
    await pick(W.gate.ok)
    await send()
    await pass(HOLD_MS)
    await open(gateOf({ state: 'done' }, [{ id: 'a0', result: 'done', at: '2026-11-21T10:00:00Z', files: [] }, { id: 'a1', result: 'done', note: 'Mine', at: '2026-11-21T10:01:00Z', files: [], refused: 'already_answered' }]))
    expect([note(), files(), button('Discard') !== undefined, el.querySelector('[data-sent]')]).toEqual(['Mine', ['mine.png'], true, null])
  })

  it('an answer written without its record is one not known, and the gate is read', async () => {
    svc.answer = async () => ({ written: {}, not_read: { refused: {} } })
    svc.read = async () => whole({ id: 'a1', result: 'done', text: null, progress: 'not_accepted' })
    await open()
    await pick(W.gate.ok)
    await send()
    await pass(HOLD_MS)
    expect(svc.reads).toBe(1)
    expect(el.querySelector('[data-sent="recorded"]')).not.toBeNull()
  })

  it('one that arrives stands under the form that is kept, which does not move and keeps its focus', async () => {
    const late = (n: number): Answer => ({ id: `a${n}`, result: 'done', at: '2026-11-21T10:00:00Z', files: [], refused: 'intent_abandoned' })
    const ended = (answers: Answer[]) => show(<GateOutput key="g1" unit={{ ...unit, abandoned: true }} gate={gateOf({}, answers)} />)
    await open()
    typeText('Mine')
    await ended([])
    const field = el.querySelector('textarea')!
    field.focus()
    for (const n of [1, 2]) {
      await ended(Array.from({ length: n }, (_, k) => late(k + 1)))
      expect(el.querySelectorAll('[data-answer]')).toHaveLength(n)
      expect(form()!.compareDocumentPosition(el.querySelector('[data-answers]')!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
      expect([el.querySelector('textarea') === field, document.activeElement === field, form()!.previousElementSibling]).toEqual([true, true, null])
    }
  })

  it('is listed with its receipt; while the gate still waits, what was written is there again', async () => {
    svc.answer = async () => ({ answer: { id: 'a1', progress: 'not_accepted' }, task: {} })
    await open()
    typeText('Mine')
    await pick(W.gate.ok)
    await send()
    await pass(HOLD_MS)
    await open(gateOf({}, [{ id: 'a1', result: 'done', note: 'Mine', at: '2026-11-21T10:00:00Z', files: [], refused: 'intent_abandoned' }]))
    expect(el.querySelector('[data-answer="not_accepted"]')!.textContent).toContain(W.gate.refused.intent_abandoned)
    expect(note()).toBe('Mine')
  })
})

describe('the files of an answer', () => {
  it.each([
    ['read back', accepted()],
    ['not read back', { written: accepted(), not_read: { refused: {} } }],
  ])('%s: are let go once it is recorded, its panel closed before and not opened again', async (_, answer) => {
    svc.answer = async () => answer
    await open()
    await choose(file('shot.png'))
    await pick(W.gate.ok)
    await send()
    await away()
    expect(held.sent.g1!.files).toHaveLength(1)
    await pass(HOLD_MS)
    expect(held.sent.g1).toMatchObject({ files: [], delivery: { step: 'recorded', id: 'a1' } })
    expect(held.drafts.has('g1')).toBe(false)
    // What is left keeps a second one out until the read has it.
    await open()
    expect(form()).toBeNull()
  })
})

describe('a gate that was answered', () => {
  it('lists every answer, oldest first: result, when, note, files, whether it reached the teamlead; a refused one its receipt', async () => {
    agents = new Map([['t', { id: 't', name: 'lead-1', role: 'teamlead' } as Agent]])
    const said = { kind: 'message', agent: 't', word: 'took_effect', reason: null, beside: null, since: null, take_back: null } as unknown as Answer['said']
    await open(gateOf({ state: 'done' }, [
      { id: 'a1', result: 'problem', note: 'It is blank', at: '2026-11-21T10:00:00Z', files: [{ id: 'f1', name: 'blank.txt', mime: 'text/plain', size: 2048 }], said },
      { id: 'a2', result: 'done', at: '2026-11-21T10:01:00Z', files: [], refused: 'already_answered' },
    ]))
    const [first, second] = [...el.querySelectorAll('[data-answer]')]
    expect(first!.textContent).toMatch(/^Needs changes · .*It is blankblank\.txt2 kB.*To the teamlead:.*took effect.*Copy message/)
    expect(second!.textContent).toMatch(/^OK · .* · not accepted: answered by another answer$/)
    expect(form()).toBeNull()
  })

  it.each([
    ['the teamlead', { id: 't', name: 'lead-1', role: 'teamlead' }, 'To the teamlead:'],
    ['the worker that waited for it', { id: 't', name: 'worker-1', role: 'worker' }, 'To worker-1:'],
    ['an agent not read: by its id, never as the teamlead', undefined, 'To t:'],
  ])('says whose the message is that its state is of: %s', async (_, agent, says) => {
    agents = agent && new Map([['t', agent as Agent]])
    const said = { kind: 'message', agent: 't', word: 'took_effect', reason: null, beside: null, since: null, take_back: null } as unknown as Answer['said']
    await open(gateOf({ state: 'done' }, [{ id: 'a1', result: 'done', at: '2026-11-21T10:00:00Z', files: [], said }]))
    expect(el.querySelector('[data-state]')!.previousElementSibling!.textContent).toBe(says)
  })
})

describe('a merge gate', () => {
  const merge = (o: Partial<Task> = {}, answers: Answer[] = []) => {
    const g = gateOf({ id: 'm1', its: { kind: 'gate', subkind: 'merge' }, ...o }, answers)
    return { ...g, input: { ...g.input, sha: 'b'.repeat(40), merge: { branch: 'feat/a', base: 'main', repository: 'app', dropped: false, shows: { implementations: [], reviews: [], findings: { open: 0, accepted: 0, rejected: 0, deferred: 0, unhandled: 0 } } } } } satisfies Task
  }
  const marks = () => radios().map(r => r.getAttribute('aria-checked') === 'true')
  const none = [false, false], no = [false, true]

  it('opens with neither answer picked, and nothing sends it until one is: not what is written, not the form’s own submit', async () => {
    await open(merge())
    expect([marks(), sender().disabled]).toEqual([none, true])
    typeText('Not before the holidays')
    await choose(file('why.png'))
    for (const again of [false, true]) {
      if (again) { await away(); await open(merge()) }
      expect([marks(), note(), files(), sender().disabled]).toEqual([none, 'Not before the holidays', ['why.png'], true])
      await act(async () => form()!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true })))
      await pass(HOLD_MS)
      expect([posts(), el.querySelector('[data-answer], [role=alert]')]).toEqual([[], null])
    }
    await act(async () => radios()[0]!.click())
    await send()
    await pass(HOLD_MS)
    expect(posts().map(([task, said]) => [task, said])).toEqual([['m1', { result: 'done', text: 'Not before the holidays' }]])
  })

  it('what was picked is kept: in a closed panel, taken back, and when it could not be sent', async () => {
    await open(merge())
    await act(async () => radios()[1]!.click())
    await away()
    await open(merge())
    expect([marks(), sender().disabled]).toEqual([no, false])
    await send()
    expect([posts(), el.querySelector('[role=alert]')!.textContent]).toEqual([[], W.gate.needWhy])
    typeText('Not yet')
    await send()
    await click(W.deliver.undo)
    expect([marks(), note()]).toEqual([no, 'Not yet'])
    svc.answer = () => Promise.reject(new Refused(422, { code: 'x', error: 'no' } as never))
    await send()
    await pass(HOLD_MS)
    expect([marks(), note(), sender().disabled]).toEqual([no, 'Not yet', false])
  })

  it('beside an answer that came when it no longer waited: that the team did not get it, and what stops the merge', async () => {
    const late = (refused: Answer['refused']): Answer[] => [{ id: 'a1', result: 'problem', note: 'do not merge', at: '2026-11-20T10:00:00Z', files: [], refused }]
    const says = 'The team did not get this answer. To stop the merge, tell the team in the conversation.'
    await open(merge({ state: 'dropped' }, late('not_waiting')))
    expect(el.querySelector('[data-answer="not_accepted"]')!.textContent).toContain(says)
    await open(merge({ state: 'done' }, late('already_answered')))
    expect(el.textContent).not.toContain(says)
    await open(gateOf({ state: 'dropped' }, late('not_waiting')))
    expect(el.textContent).not.toContain(says)
  })
})
