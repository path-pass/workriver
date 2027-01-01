// A task's detail, mounted: who did it.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Live } from '../../api/live'
import { LiveContext } from '../../api/useLive'
import '@/i18n'
import '@/i18n/next'
import type { Task, Unit } from './types'
import { AnswersContext, useAnswers } from './answers'
import { DecisionsContext, useDecisions } from './decisions'
import { GateDraftsContext } from './drafts'
import { Detail } from './TaskDetail'

declare global { var IS_REACT_ACT_ENVIRONMENT: boolean }
globalThis.IS_REACT_ACT_ENVIRONMENT = true

const gate: Task = {
  id: '2', kind: 'gate', its: { kind: 'gate', subkind: 'test' }, state: 'waiting', name: 'i14#2', title: 'Try it', agent: null, after: [],
  input: { text: 'Read the plan, then try it', causes: [], notes: [], given: [] },
  output: { evidence: [] },
}
const unit = (g: Task): Unit => ({ id: 'u1', project: 'p', tasks: [g], read: true, late: {} })

const live = new Live({ hidden: () => false }, () => 0)
let root: Root
let host: HTMLDivElement
beforeEach(() => { host = document.createElement('div'); document.body.append(host); root = createRoot(host) })
afterEach(() => { act(() => root.unmount()); host.remove() })

function Page({ u }: { u: Unit }) {
  const answers = useAnswers(), decisions = useDecisions()
  return <AnswersContext.Provider value={answers}><GateDraftsContext.Provider value={answers.drafts}><DecisionsContext.Provider value={decisions}><Detail unit={u} n={u.tasks[0]} onPick={() => {}} /></DecisionsContext.Provider></GateDraftsContext.Provider></AnswersContext.Provider>
}
const show = (u: Unit) => act(() => root.render(<LiveContext.Provider value={live}><TooltipProvider><Page u={u} /></TooltipProvider></LiveContext.Provider>))

describe('a task’s trace', () => {
  const work: Task = {
    id: '1', kind: 'implement', its: { kind: 'implement' }, state: 'done', name: 'i14#1', title: 'Do it', agent: 'impl', after: [],
    input: { text: 'Do it', causes: [], notes: [], given: [] }, output: { evidence: [] },
  }
  const label = '[aria-label="Its agent: harness and model"]'
  const trace = () => host.querySelector(label)?.textContent

  it('names the harness and the model only: no session, no file, nothing to copy', () => {
    show(unit({ ...work, trace: { harness: 'claude', model: 'claude-opus-5-5' } }))
    expect(trace()).toBe('claude · claude-opus-5-5')
    expect(host.querySelector(`${label} button`)).toBeNull()
  })

  it('says what was not known or not given', () => {
    show(unit({ ...work, trace: { harness: 'codex' } }))
    expect(trace()).toBe('codex · model not given')
    show(unit({ ...work, trace: {} }))
    expect(trace()).toBe('harness not known · model not given')
  })

  it('is not there for work no agent did', () => {
    show(unit(gate))
    expect(trace()).toBeUndefined()
  })
})
