// A gate's answer in its panel: what is written is kept until the service has accepted it (the
// result, the note, the files), the seconds it can be taken back, and what the record then says.
// Of the present page's work/GateForm.test.tsx, but for its itemised findings, its options and
// the conclusion of a discussion, which the new record does not have.
import { act, StrictMode, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import intents from '@/i18n/next/intents/en'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Refused } from '../../api/client'
import type { GateIn } from '../../api/wire'
import { RefsContext } from '../../chat/refs'
import { AnswersContext, HOLD_MS, useAnswers } from './answers'
import { GateDraftsContext } from './drafts'
import { GateOutput } from './GateForm'
import type { Answer, Task, Unit } from './types'

type Sent = [task: string, v: GateIn, files: File[]]
const svc = vi.hoisted(() => ({ sent: [] as unknown[][], answer: (): Promise<unknown> => Promise.resolve({})}))
vi.mock('../../api/conversation', () => ({ answerGate: (...a: unknown[]) => { svc.sent.push(a); return svc.answer() } }))
vi.mock('../../app/route', () => ({ go: () => {}, goToTask: () => {} }))
const posts = () => svc.sent as Sent[]

const gateOf = (o: Partial<Task> = {}, answers: Answer[] = []): Task => ({ id: 'g1', kind: 'gate', state: 'waiting', name: 'i14#8', title: 'Try it', agent: null, after: [], input: { text: 'Open it', causes: [], notes: [] }, output: { evidence: [], answers }, ...o })
const gate = gateOf()
const unit: Unit = { id: 'i1', project: 'p', tasks: [gate], read: true }
const accepted = (id = 'a1') => ({ answer: { id, progress: 'confirmed' }, task: {} })
const W = intents

let root: Root
let el: HTMLDivElement
beforeAll(async () => void (await import('@/content/Markdown')))
beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  vi.useFakeTimers()
  vi.spyOn(console, 'warn').mockImplementation(() => {})
  svc.sent.splice(0)
  svc.answer = async () => accepted()
  el = document.createElement('div')
  document.body.append(el)
  root = createRoot(el)
})
afterEach(() => { act(() => root.unmount()); el.remove(); vi.useRealTimers(); vi.restoreAllMocks(); vi.unstubAllGlobals() })

/** The page's part that outlives the panel. */
function Page({ children }: { children: ReactNode }) {
  const answers = useAnswers()
  return <AnswersContext.Provider value={answers}><GateDraftsContext.Provider value={answers.drafts}>{children}</GateDraftsContext.Provider></AnswersContext.Provider>
}
const page = (node: ReactNode) => <TooltipProvider><RefsContext.Provider value={{ project: 'p', names: {}, agents: new Map() }}><Page>{node}</Page></RefsContext.Provider></TooltipProvider>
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
const picked = () => el.querySelector('[data-gate-form] [data-state=on]')?.textContent
const form = () => el.querySelector('[data-gate-form]')
const note = () => el.querySelector('textarea')?.value

describe('an unsent gate draft', () => {
  it('starts at "Done", and keeps typing local and sends the latest text', async () => {
    const reads = vi.fn()
    const watched = { ...gate, get id() { reads(); return gate.id } }
    await open(watched)
    expect(picked()).toBe(W.gate.done)
    reads.mockClear()
    typeText('Saw it')
    typeText('Saw it again')
    expect(reads.mock.calls.length, 'the form is not drawn for a keystroke').toBe(0)
    await click(W.gate.submit)
    await pass(HOLD_MS)
    expect(posts()).toEqual([['g1', { result: 'done', text: 'Saw it again' }, []]])
  })

  it('keeps each gate’s result, note and files when its panel closes, until the answer is accepted', async () => {
    await open()
    await click(W.gate.problem)
    typeText('It is blank')
    await choose(file('blank.png'), file('log.txt', 'text/plain'))
    await open(gateOf({ id: 'g2' }))
    expect([picked(), note(), files()]).toEqual([W.gate.done, '', []])
    typeText('Another gate')
    await away()
    await open()
    expect([picked(), note()]).toEqual([W.gate.problem, 'It is blank'])
    expect(files().sort()).toEqual(['blank.png', 'log.txt'])
    await click(W.gate.submit)
    await pass(HOLD_MS)
    expect(posts()[0]!.slice(0, 2)).toEqual(['g1', { result: 'problem', text: 'It is blank' }])
    expect(posts()[0]![2].map(f => f.name)).toEqual(['blank.png', 'log.txt'])
    await open(gateOf({ id: 'g2' }))
    expect(note()).toBe('Another gate')
  })

  it('goes once the gate no longer waits, answered elsewhere', async () => {
    await open()
    typeText('mine')
    await open(gateOf({ state: 'done' }))
    expect(form()).toBeNull()
    await open()
    expect(note()).toBe('')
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
    expect(el.textContent).toContain(W.attach.unopened)
    await act(async () => el.querySelector<HTMLButtonElement>('[aria-label="Remove drop.png"]')!.click())
    expect(files().sort()).toEqual(['paste.png', 'trace.har'])
  })

  it('says which limit the files are over, and sends nothing', async () => {
    await open()
    await choose(...Array.from({ length: 21 }, (_, k) => file(`${k}.png`)))
    await click(W.gate.submit)
    expect(el.querySelector('[data-problem="tooMany"]')?.textContent).toContain('20')
    await pass(HOLD_MS)
    expect(posts()).toEqual([])
  })
})

describe('a problem', () => {
  it('needs the note: files alone, or only invisible marks, do not say what failed', async () => {
    await open()
    await click(W.gate.problem)
    expect(el.querySelector('textarea')!.getAttribute('aria-required')).toBe('true')
    await choose(file('a.png'))
    await click(W.gate.submit)
    expect(el.querySelector('[role=alert]')?.textContent).toBe(W.gate.needNote)
    typeText('\u200b\n\u202e')
    await click(W.gate.submit)
    expect(el.querySelector('[role=alert]')?.textContent).toBe(W.gate.needNote)
    typeText('It is blank')
    await click(W.gate.submit)
    expect(el.querySelector('[role=alert]')).toBeNull()
    await pass(HOLD_MS)
    expect(posts()).toHaveLength(1)
  })
})

describe('the seconds an answer can be taken back', () => {
  it('nothing is sent before them; taken back, nothing was, and the form is there with all of it', async () => {
    await open()
    await click(W.gate.problem)
    typeText('It is blank')
    await choose(file('blank.png'))
    await click(W.gate.submit)
    expect(form()).toBeNull()
    expect(el.querySelector('[data-answer="here"]')!.textContent).toContain('It is blank')
    expect(el.querySelector('[data-sent="pending"]')!.textContent).toContain(W.deliver.pending)
    expect(button(W.deliver.copy)).toBeDefined()
    await pass(HOLD_MS - 1)
    expect(posts()).toEqual([])
    await click(W.deliver.undo)
    await pass(HOLD_MS * 2)
    expect(posts()).toEqual([])
    expect([picked(), note(), files()]).toEqual([W.gate.problem, 'It is blank', ['blank.png']])
    // Sent again after it: one answer.
    await click(W.gate.submit)
    await pass(HOLD_MS)
    expect(posts()).toHaveLength(1)
  })

  it('go on when the panel closes, and can still be taken back when it opens again', async () => {
    await open()
    await click(W.gate.submit)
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
    await click(W.gate.submit)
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
    await click(W.gate.submit)
    await act(async () => root.render(null))
    await pass(HOLD_MS * 2)
    expect(posts()).toEqual([])
  })

  it('are not cut short by effects that run twice', async () => {
    await act(async () => root.render(<StrictMode>{page(<GateOutput unit={unit} gate={gate} />)}</StrictMode>))
    await click(W.gate.submit)
    await pass(HOLD_MS)
    expect(posts()).toHaveLength(1)
  })
})

describe('an answer the service did not take', () => {
  it('reopens the form with what was sent, files too, under the failed line and why; the same goes again', async () => {
    svc.answer = () => Promise.reject(new Refused(422, { kind: 'invalid', code: 'inputs.problem_without_text', params: {}, message: 'no' }))
    await open()
    await click(W.gate.problem)
    typeText('Keep this')
    await choose(file('retry.png'))
    await click(W.gate.submit)
    await pass(HOLD_MS)
    await away()
    await open()
    expect([picked(), note(), files()]).toEqual([W.gate.problem, 'Keep this', ['retry.png']])
    expect(form()!.textContent).toContain(W.deliver.failed)
    expect(form()!.querySelector('[role=alert]')).not.toBeNull()
    svc.answer = async () => accepted()
    await click(W.gate.submit)
    await pass(HOLD_MS)
    expect(posts()[1]).toEqual(posts()[0])
  })

  it('shows the record of a gate that ended over this page’s failed attempt', async () => {
    svc.answer = () => Promise.reject(new Error('lost'))
    await open()
    await click(W.gate.submit)
    await pass(HOLD_MS)
    await open(gateOf({ state: 'done' }, [{ id: 'a9', result: 'done', at: '2026-11-21T10:00:00Z', files: [] }]))
    expect(el.textContent).not.toContain(W.deliver.failed)
    expect(el.querySelectorAll('[data-answer]')).toHaveLength(1)
  })
})

describe('an answer recorded and not accepted', () => {
  it('is listed with its receipt; while the gate still waits, what was written is there again', async () => {
    svc.answer = async () => ({ answer: { id: 'a1', progress: 'not_accepted' }, task: {} })
    await open()
    typeText('Mine')
    await click(W.gate.submit)
    await pass(HOLD_MS)
    await open(gateOf({}, [{ id: 'a1', result: 'done', note: 'Mine', at: '2026-11-21T10:00:00Z', files: [], refused: 'intent_abandoned' }]))
    expect(el.querySelector('[data-answer="not_accepted"]')!.textContent).toContain(W.gate.refused.intent_abandoned)
    expect(note()).toBe('Mine')
  })
})

describe('a gate that was answered', () => {
  it('lists every answer, oldest first: result, when, note, files, whether it reached the teamlead; a refused one its receipt', async () => {
    const said = { kind: 'message', agent: 't', word: 'took_effect', reason: null, beside: null, since: null, take_back: null } as unknown as Answer['said']
    await open(gateOf({ state: 'done' }, [
      { id: 'a1', result: 'problem', note: 'It is blank', at: '2026-11-21T10:00:00Z', files: [{ id: 'f1', name: 'blank.txt', mime: 'text/plain', size: 2048 }], said },
      { id: 'a2', result: 'done', at: '2026-11-21T10:01:00Z', files: [], refused: 'already_answered' },
    ]))
    const [first, second] = [...el.querySelectorAll('[data-answer]')]
    expect(first!.textContent).toMatch(/^Problem · .*It is blankblank\.txt2 kB.*To the teamlead:.*took effect.*Copy message/)
    expect(second!.textContent).toMatch(/^Done · .* · not accepted: answered by another answer$/)
    expect(form()).toBeNull()
  })
})
