// A gate's answer and a drop still in their seconds, with no panel open: what a read shows of the
// task, its intent and its team takes them back, or leaves them to be sent.
import { act, useState } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { Live } from '../../api/live'
import { LiveContext } from '../../api/useLive'
import type { IntentState, TaskDetail, TeamState } from '../../api/wire'
import { AnswersContext, HOLD_MS, useAnswers, type Answers } from './answers'
import { DecisionsContext, useDecisions, type Decisions } from './decisions'
import { useEnded } from './ended'

const svc = vi.hoisted(() => ({ sent: [] as string[], reply: undefined as Promise<unknown> | undefined }))
const sends = vi.hoisted(() => (what: string) => () => { svc.sent.push(what); return svc.reply ?? Promise.resolve({ answer: { id: 'a1', progress: 'confirmed' } }) })
vi.mock('../../api/conversation', () => ({ answerGate: sends('answer'), dropTask: sends('drop') }))

type Tasks = Pick<TaskDetail, 'id' | 'state'>[] | undefined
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
  it.each<[string, Read, string[]]>([
    ['nothing read', ['i1', undefined], ['answer', 'drop']],
    ['all under way', ['i1', on, at('waiting', 'doing')], ['answer', 'drop']],
    ['tasks not read', ['i1', on], ['answer', 'drop']],
    ['the task not started', ['i1', on, at('waiting', 'todo')], ['answer', 'drop']],
    ['the intent abandoned', ['i1', { ...on, intent: 'abandoned' }], []],
    ['the intent abandoned, its tasks as they were', ['i1', { ...on, intent: 'abandoned' }, at('waiting', 'doing')], []],
    ['another intent abandoned', ['i2', { ...on, intent: 'abandoned' }], ['answer', 'drop']],
    ['the intent done', ['i1', { ...on, intent: 'done' }], ['answer']],
    ['the team stopped', ['i1', { ...on, team: 'stopped' }], ['answer']],
    ['no team', ['i1', { ...on, team: undefined }], ['answer']],
    ['the gate answered elsewhere', ['i1', on, at('answered', 'doing')], ['drop']],
    ['the gate dropped', ['i1', on, at('dropped', 'doing')], ['drop']],
    ['the task delivered', ['i1', on, at('waiting', 'delivered')], ['answer']],
    ['the task dropped', ['i1', on, at('waiting', 'dropped')], ['answer']],
  ])('%s', async (_, read, sent) => {
    await act(async () => see(read))
    await pass(HOLD_MS + 50)
    expect(svc.sent.sort()).toEqual(sent)
    // Taken back, what was written is there; nothing is held.
    if (!sent.includes('answer')) expect([answers.drafts.get('g')?.note, answers.sent.g]).toEqual(['Saw it', undefined])
    if (!sent.includes('drop')) expect([decisions.notes.get('t'), decisions.made.t]).toEqual(['superseded', undefined])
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
