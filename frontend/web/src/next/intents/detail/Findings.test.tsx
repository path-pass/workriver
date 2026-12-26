// A review's findings, mounted: the reason of a decision, and a decision's note kept while it is written.
import { act, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import '@/i18n'
import type { Unit } from '@/planning/types'
import type { Attachment } from '@/attachments/types'
import { ActContext, type Act } from '@/work/actions'
import type { Task } from '@/work/types'
import { TaskDraftsContext, useTaskDrafts } from '@/work/drafts'
import { Findings } from './Findings'

declare global { var IS_REACT_ACT_ENVIRONMENT: boolean }
globalThis.IS_REACT_ACT_ENVIRONMENT = true

const plan: Attachment = { id: 'a1', name: 'plan-b.zh-CN.md', url: '/api/attachments/a1', type: 'text/markdown' }
const shot: Attachment = { id: 'a2', name: 'before.png', url: '/api/attachments/a2', type: 'image/png' }
const gate: Task = {
  id: '2', kind: 'gate', gate: 'test', state: 'waiting', taskId: '2', title: 'Try it', agent: null, writing: false,
  inputs: [{ from: '1', primary: true }], input: { text: 'Read the plan, then try it', causes: [], steps: [] },
  output: { commits: [], attachments: [plan, shot] }, plans: [],
}
const unit = (g: Task): Unit => ({ id: 'u1', title: 'Unit', purpose: '', repo: '/r', branch: 'b', status: 'active', tasks: [g], commits: [] } as unknown as Unit)
const acts: Act = { submitGate: () => {}, decide: () => {}, undo: () => {}, choreDone: () => {}, merge: async () => {}, delivery: {}, message: {}, retry: {} }

let root: Root
let host: HTMLDivElement
beforeEach(() => { host = document.createElement('div'); document.body.append(host); root = createRoot(host) })
afterEach(() => { act(() => root.unmount()); host.remove(); vi.restoreAllMocks(); vi.unstubAllGlobals() })

function FormProviders({ children }: { children: ReactNode }) {
  const drafts = useTaskDrafts()
  return (
    <TooltipProvider>
      <ActContext.Provider value={acts}>
        <TaskDraftsContext.Provider value={drafts}>{children}</TaskDraftsContext.Provider>
      </ActContext.Provider>
    </TooltipProvider>
  )
}

// Of the present panel, the part that draws them.
const show = (u: Unit) => act(() => root.render(
  <FormProviders><Findings unit={u} n={u.tasks[0]} onPick={() => {}} /></FormProviders>,
))
const button = (name: string) => [...host.querySelectorAll('button')].find(b => (b.getAttribute('aria-label') ?? b.textContent) === name)!
const enter = (field: HTMLInputElement, text: string) => {
  const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!
  act(() => { set.call(field, text); field.dispatchEvent(new Event('input', { bubbles: true })) })
}

describe('a finding decided by the manager', () => {
  it('shows the reason in its details without a delivery record', () => {
    const review: Task = {
      id: '2', kind: 'review', state: 'done', taskId: '2', title: 'Review tokens', agent: null, writing: false,
      inputs: [{ from: '1', primary: true }], input: { text: '', causes: [] }, plans: [],
      output: { findings: [{
        id: 'P2-1', severity: 'P2', problem: 'Expired tokens still work', impact: '', evidence: [],
        state: 'accepted', decidedBy: 'agent', note: 'Expired tokens can be reused', leadsTo: [],
      }] },
    }
    show(unit(review))
    act(() => host.querySelector<HTMLButtonElement>('button[aria-label="Details of P2-1"]')!.click())
    expect(host.textContent).toContain('Expired tokens can be reused')
  })
})

it('keeps the decision note with its finding through navigation and amendments', () => {
  const review: Task = {
    ...gate, kind: 'review', state: 'done', title: 'Review the change',
    output: { findings: [{
      id: 'P2-1', severity: 'P2', problem: 'Expired tokens still work', impact: '', evidence: [],
      state: 'open', leadsTo: [],
    }] },
  }
  const first = unit(review)
  const second = { ...first, id: 'u2' }
  const open = () => act(() => button('Details of P2-1').click())
  const note = () => host.querySelector<HTMLInputElement>('input[aria-label="Note for the agent (optional)"]')

  show(first)
  open()
  enter(note()!, 'Check the token expiry too')
  open()
  expect(note()).toBeNull()
  open()
  expect(note()?.value).toBe('Check the token expiry too')

  show(second)
  expect(note()?.value).toBe('')
  enter(note()!, 'Update the error message')
  show(first)
  expect(note()?.value).toBe('Check the token expiry too')
  show(second)
  expect(note()?.value).toBe('Update the error message')
  act(() => button('Accept').click())
  expect(note()?.value).toBe('')

  const replacement = { ...review.output.findings![0], problem: 'Refresh fails after expiry' }
  show(unit({ ...review, output: { findings: [replacement] } }))
  expect(note()?.value).toBe('Check the token expiry too')
})
