// A gate's answer and a drop still in their seconds, with no panel open: what a read shows of the
// task, its intent and its team takes them back, or leaves them to be sent.
import { act, useState } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { Live } from '../../api/live'
import { LiveContext } from '../../api/useLive'
import type { IntentState, TaskDetail, TaskState, TeamState } from '../../api/wire'
import { AnswersContext, HOLD_MS, useAnswers, type Answers } from './answers'
import { DecisionsContext, useDecisions, type Decisions } from './decisions'
import { useEnded } from './ended'
import type { Finding } from './types'

const svc = vi.hoisted(() => ({ sent: [] as string[], reply: undefined as Promise<unknown> | undefined }))
const sends = vi.hoisted(() => (what: string) => () => { svc.sent.push(what); return svc.reply ?? Promise.resolve({ answer: { id: 'a1', progress: 'confirmed' } }) })
vi.mock('../../api/conversation', () => ({ answerGate: sends('answer'), dropTask: sends('drop'), decideFinding: sends('decide') }))

type Tasks = (Pick<TaskDetail, 'id' | 'state'> & Partial<Pick<TaskDetail, 'findings' | 'amended_at'>>)[] | undefined
type Read = [id: string, at: { intent: IntentState; team: TeamState | undefined } | undefined, tasks?: Tasks]
let root: Root, answers: Answers, decisions: Decisions, see: (r: Read) => void
const live = new Live({ hidden: () => false }, () => 0)
const Seen = ({ read }: { read: Read }) => { useEnded(...read); return null }
function Page() {
  answers = useAnswers()
  decisions = useDecisions()
  const [read, setRead] = useState<Read>(['i1', undefined])
  see = setRead
  return <AnswersContext.Provider value={answers}><DecisionsContext.Provider value={decisions}><Seen read={read} /></DecisionsContext.Provider></AnswersContext.Provider>
}
const pass = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms) })

beforeEach(async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  vi.useFakeTimers()
  svc.sent.splice(0)
  svc.reply = undefined
  root = createRoot(document.createElement('div'))
  await act(async () => root.render(<LiveContext.Provider value={live}><Page /></LiveContext.Provider>))
  await act(async () => {
    const draft = { result: 'done' as const, note: 'Saw it', files: [] }
    answers.drafts.set('g', draft)
    answers.submit('g', 'i1', draft, [])
    decisions.notes.set('t', 'superseded')
    decisions.drop('t', 'i1')
  })
})
afterEach(() => { act(() => root.unmount()); vi.useRealTimers(); vi.unstubAllGlobals() })

describe('what is still in its seconds', () => {
  const on = { intent: 'delegated', team: 'working' } as const
  const at = (g: TaskDetail['state'], t: TaskDetail['state']): Tasks => [{ id: 'g', state: g }, { id: 't', state: t }]
  // Every state of each target, and what is still sent when a read shows it.
  const both = ['answer', 'drop'], answer = ['answer'], drop = ['drop']
  const GATE: Record<TaskState, string[]> = { todo: both, doing: both, waiting: both, delivered: both, answered: drop, dropped: drop }
  const TASK: Record<TaskState, string[]> = { todo: both, doing: both, waiting: both, delivered: answer, answered: answer, dropped: answer }
  const INTENT: Record<IntentState, string[]> = { draft: both, delegated: both, done: [], abandoned: [] }
  const TEAM: Record<TeamState, string[]> = { starting: both, working: both, failed: both, finished: [], stopped: answer }
  const each = <K extends string>(of: Record<K, string[]>, name: string, read: (state: K) => Read) => (Object.keys(of) as K[]).map((k): [string, Read, string[]] => [`${name} ${k}`, read(k), of[k]])
  it.each<[string, Read, string[]]>([
    ['nothing read', ['i1', undefined], both],
    ['tasks not read', ['i1', on], both],
    ['no team', ['i1', { ...on, team: undefined }], both],
    ['another intent abandoned', ['i2', { ...on, intent: 'abandoned' }], both],
    ['the intent abandoned, its tasks as they were', ['i1', { ...on, intent: 'abandoned' }, at('waiting', 'doing')], []],
    ...each(GATE, 'the gate', g => ['i1', on, at(g, 'doing')]),
    ...each(TASK, 'the task', t => ['i1', on, at('waiting', t)]),
    ...each(INTENT, 'the intent', intent => ['i1', { ...on, intent }]),
    ...each(TEAM, 'the team', team => ['i1', { ...on, team }]),
  ])('%s', async (_, read, sent) => {
    await act(async () => see(read))
    await pass(HOLD_MS + 50)
    expect(svc.sent.sort()).toEqual(sent)
    // Taken back, what was written is there; nothing is held.
    if (!sent.includes('answer')) expect([answers.drafts.get('g')?.note, answers.sent.g]).toEqual(['Saw it', undefined])
    if (!sent.includes('drop')) expect([decisions.notes.get('t'), decisions.made.t]).toEqual(['superseded', undefined])
  })

  // A decision on `f` of the review `r`, last read with a correction at 10: what the reads after show.
  it.each<[string, Tasks, boolean]>([
    ['its review not read', at('waiting', 'doing'), true],
    ['a list read without its findings', [{ id: 'r', state: 'delivered', amended_at: '2026-12-20T11:00:00Z' }], true],
    ['it, still there after a correction', [{ id: 'r', state: 'delivered', amended_at: '2026-12-20T11:00:00Z', findings: [{ id: 'f' }] as TaskDetail['findings'] }], true],
    ['an older read, before it was added', [{ id: 'r', state: 'delivered', amended_at: '2026-12-20T09:00:00Z', findings: [] }], true],
    ['one from before any correction', [{ id: 'r', state: 'delivered', findings: [] }], true],
    ['another list in its place', [{ id: 'r', state: 'delivered', amended_at: '2026-12-20T11:00:00Z', findings: [{ id: 'g' }] as TaskDetail['findings'] }], false],
    ['an empty one', [{ id: 'r', state: 'delivered', amended_at: '2026-12-20T11:00:00Z', findings: [] }], false],
  ])('a decision on a finding: %s', async (_, tasks, sent) => {
    await act(async () => {
      decisions.drawn.set('r', new Map([['f', { amended: '2026-12-20T10:00:00Z', f: { id: 'f' } as Finding }]]))
      decisions.notes.set('f', 'with a set')
      decisions.decide('f', 'revise')
    })
    await act(async () => see(['i1', on, tasks]))
    await pass(HOLD_MS + 50)
    expect([svc.sent.includes('decide'), decisions.made.f?.step, decisions.notes.get('f')]).toEqual(sent ? [true, 'recorded', undefined] : [false, 'replaced', 'with a set'])
  })

  it('a pick at a question is taken back with what was picked', async () => {
    await act(async () => {
      const draft = { result: 'answered' as const, picked: 'a', note: 'why', files: [] }
      answers.drafts.set('q', draft)
      answers.submit('q', 'i1', draft, [])
    })
    await act(async () => see(['i1', { ...on, intent: 'abandoned' }]))
    await pass(HOLD_MS + 50)
    expect([svc.sent, answers.sent.q, answers.drafts.get('q')]).toEqual([[], undefined, { result: 'answered', picked: 'a', note: 'why', files: [] }])
  })

  it('the list still says todo of a gate its own read has waiting, then catches up: sent once', async () => {
    await act(async () => see(['i1', on, at('todo', 'doing')]))
    await pass(HOLD_MS / 2)
    expect(answers.sent.g?.delivery.step).toBe('pending')
    await act(async () => see(['i1', on, at('waiting', 'doing')]))
    await pass(HOLD_MS)
    expect(svc.sent.filter(s => s === 'answer')).toEqual(['answer'])
  })

  it('in the code view, no tasks read: the last gate dropped and the team finished, the answer is not sent', async () => {
    await act(async () => see(['i1', on]))
    await pass(HOLD_MS / 2)
    await act(async () => see(['i1', { ...on, team: 'finished' }]))
    await pass(HOLD_MS)
    expect([svc.sent.includes('answer'), answers.sent.g, answers.drafts.get('g')?.note]).toEqual([false, undefined, 'Saw it'])
  })

  it('one on its way is left alone', async () => {
    let done!: (v: unknown) => void
    svc.reply = new Promise(ok => (done = ok))
    await pass(HOLD_MS + 50)
    await act(async () => see(['i1', { intent: 'abandoned', team: 'stopped' }]))
    act(() => { answers.undo('g'); decisions.undo('t') })
    expect([answers.sent.g?.delivery.step, decisions.made.t?.step]).toEqual(['sending', 'sending'])
    await act(async () => done({ answer: { id: 'a1', progress: 'confirmed' } }))
    expect([svc.sent.sort(), answers.sent.g?.delivery.step, decisions.made.t?.step]).toEqual([['answer', 'drop'], 'recorded', 'recorded'])
  })
})
