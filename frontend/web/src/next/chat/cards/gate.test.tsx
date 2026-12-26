// A gate's card (page.md 8.2, W26), drawn from the gate cards the service wrote in its own
// tests (__fixtures__/cards.json): one waiting, one answered twice (the second not accepted).
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeAll, beforeEach, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Refused } from '../../api/client'
import type { Message } from '../../api/wire'
import { MessageRow, RowContext } from '../Message'
import { Opened, OpenedContext } from '../opened'
import { RefsContext } from '../refs'
import fx from './__fixtures__/cards.json'
import { CardPlace } from './Card'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const svc = vi.hoisted(() => ({ asked: [] as unknown[][], answer: (): Promise<unknown> => Promise.resolve({}) }))
vi.mock('../../api/calls', () => ({
  answerGate: (...a: unknown[]) => {
    svc.asked.push(a)
    return svc.answer()
  },
}))
vi.mock('../../app/route', () => ({ go: () => {} }))

const f = fx as unknown as { threads: Record<'gate' | 'waits', Message[]> }
const waiting = f.threads.waits.find(m => m.record?.kind === 'gate')!
const answered = f.threads.gate.find(m => m.record?.kind === 'gate')!

beforeAll(async () => {
  await import('@/content/Markdown')
})
let opened: Opened
let host: HTMLDivElement, root: Root
beforeEach(() => {
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  opened = new Opened()
  svc.asked.splice(0)
  svc.answer = () => Promise.resolve({ answer: answered.record!.task!.answers![0], task: answered.record!.task })
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

const draw = (m: Message) =>
  act(async () =>
    root.render(
      <TooltipProvider>
        <RefsContext.Provider value={{ project: m.project, names: {}, agents: new Map() }}>
          <RowContext.Provider value={{}}>
            <OpenedContext.Provider value={opened}>
            <CardPlace.Provider value={{ intentNo: 'i1' }}>
              <MessageRow m={m} at={false} />
            </CardPlace.Provider>
            </OpenedContext.Provider>
          </RowContext.Provider>
        </RefsContext.Provider>
      </TooltipProvider>,
    ),
  )
const card = () => host.querySelector('[data-card="gate"]')!
const text = () => card().textContent!.replace(/\s+/g, ' ')
const button = (label: string) => [...card().querySelectorAll('button')].find(b => b.textContent === label)
const press = (label: string) => act(async () => button(label)!.click())
function type(value: string) {
  const area = card().querySelector('textarea')!
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(area, value)
    area.dispatchEvent(new Event('input', { bubbles: true }))
  })
}

it('a gate waiting: its name, title, "waiting for you" and its text; "done" answers it', async () => {
  await draw(waiting)
  const task = waiting.record!.task!
  expect(text()).toContain(`i1#${task.no}gate: ${task.title}`)
  expect(card().querySelector('[data-gate-state="waiting"]')!.className).toContain('text-you-ink')
  expect(text()).toContain(task.text)
  expect(card().querySelector('[data-answers]')).toBeNull()
  await press('done')
  expect(svc.asked).toEqual([[task.id, { result: 'done' }]])
})

it('"problem" needs what happened, and sends it with the gate the card shows', async () => {
  await draw(waiting)
  await press('problem…')
  expect(button('send problem')!.disabled).toBe(true)
  type('  ')
  expect(button('send problem')!.disabled).toBe(true)
  type('the page is blank')
  await press('send problem')
  expect(svc.asked).toEqual([[waiting.record!.task!.id, { result: 'problem', text: 'the page is blank' }]])
})

it('"problem" opened and its text stay when the row is dropped and drawn again (opened.ts)', async () => {
  await draw(waiting)
  await press('problem…')
  type('the page is blank')
  await act(async () => root.render(<></>))
  await draw(waiting)
  expect(card().querySelector('textarea')!.value).toBe('the page is blank')
  expect(button('send problem')!.disabled).toBe(false)
})

it('a refusal is shown in place, and the gate can be answered again', async () => {
  svc.answer = () => Promise.reject(new Refused(422, { kind: 'invalid', code: 'inputs.problem_without_text', params: {}, message: 'a problem says what it is' }))
  await draw(waiting)
  await press('done')
  expect(card().querySelector('[role="alert"]')).not.toBeNull()
  expect(button('done')!.disabled).toBe(false)
})

it('a gate answered: no buttons; every answer, oldest first, with its receipt', async () => {
  await draw(answered)
  expect(card().querySelector('[data-gate-state="answered"]')).not.toBeNull()
  expect(card().querySelector('[data-verdicts]')).toBeNull()
  const answers = [...card().querySelectorAll('[data-answer]')].map(a => [a.getAttribute('data-answer'), a.textContent])
  expect(answers).toEqual([
    ['confirmed', 'answered: problem · the page is blank'],
    ['not_accepted', 'done · not accepted: answered by another answer'],
  ])
})

it('a confirmed done reads answered: done', async () => {
  const done = structuredClone(answered)
  const a = done.record!.task!.answers![0]!
  Object.assign(a, { result: 'done', text: null })
  await draw(done)
  expect(card().querySelector('[data-answer="confirmed"]')?.textContent).toBe('answered: done')
})

it('a gate whose predecessor was dropped says so and is still answerable', async () => {
  const dropped = { ...waiting, record: { ...waiting.record!, task: { ...waiting.record!.task!, predecessor_dropped: true } } }
  await draw(dropped)
  expect(text()).toContain('The task before it was dropped; the gate can still be answered.')
  expect(button('done')).toBeDefined()
})

it('once its answer came back, "done" is off until the record changes: the answer is drawn from the write itself', async () => {
  // The reviewer's window: W26 answered, the conversation not read again yet.
  const after = answered.record!.task!
  await draw(waiting)
  await press('done')
  expect(svc.asked).toHaveLength(1)
  expect(button('done')).toBeUndefined()
  expect(card().querySelector(`[data-gate-state="${after.state}"]`)).not.toBeNull()
  // A read from before the answer (the same record) changes nothing.
  await draw({ ...waiting })
  expect(button('done')).toBeUndefined()
  // A record read that differs is drawn again: still waiting, it is answerable.
  await draw({ ...waiting, record: { ...waiting.record!, task: { ...waiting.record!.task!, text: 'read again' } } })
  expect(button('done')?.disabled).toBe(false)
})
