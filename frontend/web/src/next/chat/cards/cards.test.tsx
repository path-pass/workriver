// The cards that are only shown (page.md 8.1), drawn from the messages the service wrote in its
// own tests (__fixtures__/cards.json): each record kind the service posts is a card, with what
// its record carries and "copy id"; a system message with no record stays one quiet line.
import i18n from 'i18next'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Live } from '../../api/live'
import { LiveContext } from '../../api/useLive'
import type { Message } from '../../api/messages'
import type { Agent, AgentNotice, RecordKind } from '../../api/wire'
import { ShowWork } from '../../app/showConversation'
import { MessageRow, RowContext } from '../Message'
import { Opened, OpenedContext } from '../opened'
import { Outboxes, OutboxesContext } from '../outbox'
import { RefsContext } from '../refs'
import fx from './__fixtures__/cards.json'
import { CardPlace } from './Card'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const moved: unknown[] = []
const full = vi.fn()
/** One column at a time, the work comes into view (page.md 13). */
const shown = vi.fn()
vi.mock('../../app/route', () => ({ go: (a: unknown) => void moved.push(a), goToView: (a: unknown) => void moved.push(a), goToMessage: (m: Message) => void moved.push(m), goToTask: (project: string, t: { id: string; intent: string; root?: string }) => void moved.push({ task: t, project }), goToSchedule: (project: string, schedule: string) => void moved.push({ schedule, project }), answerable: (m: Message) => ({ card: m.id }), goToAnswer: (page: object) => void moved.push(page) }))
// A file request's card reads its whole request (R11): the one the service answered for it.
vi.mock('../../api/calls', async () => {
  const { asks } = (await import('./__fixtures__/cards.json')).default as unknown as { asks: Record<string, { card: Message; request: unknown }> }
  return { message: (id: string) => full(id), approvalRequest: async (id: string) => Object.values(asks).find(a => a.card.record!.approval!.id === id)!.request }
})

type Thread = Message[]
const f = fx as unknown as {
  threads: Record<'done' | 'review' | 'gate' | 'waits' | 'second' | 'third' | 'failed', Thread>
  asks: Record<string, { card: Message; settled: Message }>
  needs: { messages: { items: Message[] } }
  todo: Message
  asked: Record<'open' | 'answered', Message>
}

const ALL: RecordKind[] = [
  'task', 'assigned', 'delivered', 'gate', 'gate_answered', 'task_noted', 'task_dropped', 'task_held', 'finding', 'finding_noted', 'finding_decided', 'line', 'team', 'intent', 'todo',
  'merge_request', 'merge_result', 'agent', 'approval', 'question', 'delivery_failed', 'found_merged', 'rules', 'schedule', 'schedule_suggestion',
]
const of = (t: Thread, kind: RecordKind) => t.find(m => m.record?.kind === kind)!

// The conversation's agents, by the ids the records name: the page reads them (agents.ts).
const agent = (id: string, name: string): Agent => ({
  id, machine: 'm', project: 'p', intent: null, role: 'worker', name, harness: 'codex', model: null, generation: 1, turn: 0, state: 'idle', state_since_ms: 0,
  unusable_reason: null, unusable_since_ms: null, started_by: null, start_error: null, runs_model: null, runs_version: null, closed_generation: null, blind: null, start_again: false, situation: { row: 'idle' },
})
const worker = of(f.threads.done, 'delivered').author as { kind: 'agent'; agent: string }
const lead = of(f.threads.done, 'assigned').author as { kind: 'agent'; agent: string }
// What the fixtures do not hold: a merge without the user's yes, a schedule's messages, a changed text of the rules.
const found = { line: 2, branch: 'feat/x', commit: '3f9c2a7184d05be6c1f7a90be2d4416f0c83d5a9', base: 'main', machine: 'shop-server' }
const foundMerged = (merged?: typeof found): Message => ({ ...f.todo, text: "the service's line", record: { kind: 'found_merged', id: 'l2', merged } })
const PARAGRAPH = 'Scheduled instruction put in force by the user (every hour). Answer once.\n\nThe instruction:\n'
const scheduled = (over: object): Message => ({
  id: 'm1', project: 'p', pos: 1, kind: 'system', draft: null, place: { channel: { kind: 'project', id: 'p' }, root: null }, author: { kind: 'system' }, recipient: 'manager',
  text: `${PARAGRAPH}Read the issues.\n\nThe instruction:\nagain`, long: false, created_at: '2027-01-02T07:00:00Z', record: { kind: 'schedule', id: 's1' }, attachments: [], ...over,
}) as unknown as Message
const suggestion = (state: string) => scheduled({ author: lead, recipient: 'human', text: 'It helps.', record: { kind: 'schedule_suggestion', id: 's1', schedule: { state } } })
const answered = scheduled({ text: 'The user accepted your suggested schedule.', record: { kind: 'schedule_suggestion', id: 's1', schedule: { state: 'active' } } })
const every: Message[] = [
  ...Object.values(f.threads).flat(), ...Object.values(f.asks).map(a => a.card), ...f.needs.messages.items, f.todo, f.asked.answered,
  foundMerged(found), scheduled({}), suggestion('proposed'), suggestion('declined'), answered,
  scheduled({ text: 'The user changed this project’s rules.', record: { kind: 'rules', id: 'r1', rules: { audience: 'leads' } } }),
]
const failedTo = of(f.threads.failed, 'delivery_failed').record!.failed!.said.agent
const agents = new Map([
  [worker.agent, agent(worker.agent, 'worker-3')],
  [lead.agent, agent(lead.agent, 'lead-1')],
  [failedTo, agent(failedTo, 'worker-9')],
])

// The Markdown renderer is loaded when first shown: loaded before, so a card's text is there when it is drawn.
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
  moved.splice(0)
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

async function draw(m: Message, openThread?: () => void) {
  await act(async () => {
    root.render(
      <LiveContext.Provider value={new Live({ hidden: () => false }, () => 0)}>
        <TooltipProvider>
          <RefsContext.Provider value={{ project: m.project, names: {}, agents }}>
            <RowContext.Provider value={{ openThread }}>
              <OutboxesContext.Provider value={new Outboxes()}>
              <OpenedContext.Provider value={opened}>
              <CardPlace.Provider value={{ intentNo: 'i1' }}>
                <ShowWork.Provider value={shown}><MessageRow m={m} at={false} /></ShowWork.Provider>
              </CardPlace.Provider>
              </OpenedContext.Provider>
              </OutboxesContext.Provider>
            </RowContext.Provider>
          </RefsContext.Provider>
        </TooltipProvider>
      </LiveContext.Provider>,
    )
  })
  await vi.waitFor(() => expect(host.querySelector('[data-card]')).not.toBeNull())
}
const card = () => host.querySelector('[data-card]')!
const text = () => card().textContent!.replace(/\s+/g, ' ')
const click = (label: string) =>
  act(async () => [...card().querySelectorAll('button')].find(b => b.textContent === label)!.click())

it('the fixtures hold every kind of record the service posts', () => {
  expect(new Set(every.map(m => m.record?.kind).filter(Boolean))).toEqual(new Set(ALL))
})

it('every card is the record, with "copy id" of its record', async () => {
  for (const m of every.filter(m => m.record !== null)) {
    await draw(m)
    expect(card().getAttribute('data-card'), m.text).toBe(m.record!.kind)
    expect(card().querySelector('[data-copy-id]')!.getAttribute('data-copy-id')).toBe(m.record!.id)
  }
})

it('in a channel a card the user answers is a block: a request, a question, a gate, a suggested change of the rules, a suggested schedule; every other lies on the ground', async () => {
  const gate = (m: Message) => m.record?.kind === 'task' && m.record.task?.kind === 'gate'
  const suggests = (m: Message) => m.record?.kind === 'schedule_suggestion' && m.author.kind === 'agent'
  // workriver's own word on a version of the rules asks nothing.
  const rules = (author: Message['author']): Message => ({ ...f.todo, author, record: { kind: 'rules', id: 'v1', rules: { audience: 'everyone' } } as Message['record'] })
  const suggested = rules({ kind: 'agent', agent: lead.agent })
  const top = [...every.filter(m => m.record !== null && m.place.root === null), suggested, rules({ kind: 'system' })]
  expect(top.some(gate)).toBe(true)
  for (const m of top) {
    await draw(m, () => {})
    expect(host.querySelector('[data-message]')!.hasAttribute('data-talk-block'), `${m.record!.kind}: ${m.text}`).toBe(['approval', 'question'].includes(m.record!.kind) || gate(m) || m === suggested || suggests(m))
    await draw(m)
    expect(host.querySelector('[data-talk-block]')).toBeNull()
  }
})

describe("a task's events", () => {
  it('made: its name, kind and title, to whom it is assigned, and the way to its panel', async () => {
    await draw(of(f.threads.done, 'task'))
    expect(text()).toContain('i1#1')
    expect(text()).toContain('Implement: a task')
    expect(text()).toContain('assigned to worker-3')
    const m = of(f.threads.done, 'task')
    await click('see it')
    expect(moved.pop()).toMatchObject({ project: m.project, task: { id: m.record!.id, intent: m.place.channel.id } })
    const made = of(f.threads.done, 'task')
    await draw({ ...made, record: { ...made.record!, task: { ...made.record!.task!, agent: null } } })
    expect(text()).toContain('not assigned')
  })

  it('a gate, which is nobody\'s: its card does not say "not assigned"', async () => {
    await draw(of(f.threads.gate, 'task'))
    expect(text()).toContain('see it')
    expect(text()).not.toContain('·')
    expect(text()).not.toContain('not assigned')
  })

  it('assigned: to whom', async () => {
    await draw(of(f.threads.done, 'assigned'))
    expect(text()).toContain('assigned to worker-3')
  })

  it('assigned again, to another: each line says whom it told, whoever has the task now', async () => {
    const second = of(f.threads.done, 'assigned')
    const first = { ...second, id: 'm-first', recipient: `agent:${failedTo}` }
    for (const [m, who] of [[first, 'worker-9'], [second, 'worker-3']] as const) {
      await draw(m)
      expect(text()).toContain(`assigned to ${who}`)
    }
  })

  it("delivered: by whom, in one line with a link to the task's panel, where the note is; a review's with its commit and findings' count", async () => {
    const m = of(f.threads.done, 'delivered')
    await draw(m)
    expect(text()).toContain('delivered by worker-3')
    expect(card().querySelector('[data-text]')).toBeNull()
    await click('see the result')
    expect(moved.pop()).toEqual({ project: m.project, task: { id: m.record!.id, intent: m.place.channel.id, root: m.place.root } })
    expect(shown).toHaveBeenCalledOnce()
    // What the delivery counted, whatever checks and findings there are now.
    await draw({ ...m, record: { ...m.record!, task: { ...m.record!.task!, counted: { passed: 2, failed: 1, not_said: 1, p1: 0, p2: 0, p3: 0 } } } })
    expect(text()).toContain('· 2 passed, 1 failedsee the result')
    // Its files are its panel's.
    await draw({ ...m, attachments: [{ id: 'f1', name: 'blank.png', mime: 'image/png', size: 1 }] })
    expect(host.querySelector('[data-files]')).toBeNull()
    const review = of(f.threads.review, 'delivered')
    await draw(review)
    expect(text()).toContain('· a1b2c3d4· 1 finding: P1 1see the result')
    expect(card().querySelector('[data-head-line]')!.textContent, 'its link in the same row').toMatch(/P1 1see the result$/)
    expect(card().querySelector('[data-text]')).toBeNull()
    await click('see the result')
    expect(moved.pop()).toEqual({ project: review.project, task: { id: review.record!.id, intent: review.place.channel.id, root: review.place.root } })
  })

  it("a gate waiting: one line with a link to its page, where it is answered; no text of it, no button that answers", async () => {
    const m = of(f.threads.waits, 'gate')
    const task = m.record!.task!
    await draw(m)
    expect(card().querySelector('[data-head-line]')!.textContent).toBe(`i1#${task.no}Manual step: ${task.title}· waiting for youanswer it`)
    expect(card().querySelector('[data-gate-state="waiting"]')!.className).toContain('text-you-ink')
    expect(card().querySelector('[data-text], textarea, form')).toBeNull()
    await click('answer it')
    expect(moved.pop()).toEqual({ card: m.id, task: task.id })
    expect(shown).toHaveBeenCalledOnce()
  })

  it.each([
    ['test', false, 'OK', 'Needs changes'],
    ['decide', false, 'OK', 'Needs changes'],
    ['deploy', false, 'done', 'problem'],
    ['merge', false, 'Yes', 'No'],
    ['decide', true, 'None of these', 'problem'],
  ] as const)('%s with options %s: the card and receipt agree on each result', async (subkind, choice, yes, no) => {
    for (const kind of ['gate', 'gate_answered'] as const) {
      const m = of(f.threads.gate, kind)
      for (const [result, word] of [[choice ? 'answered' : 'done', yes], ['problem', no]] as const) {
        await draw({ ...m, record: { ...m.record!, task: { ...m.record!.task!, subkind, choice, result } } })
        expect(text()).toContain('· answered: ' + word + 'see it')
      }
    }
  })

  it('a gate answered: its card and the notice are one line each, with the result and a link; its note and files are in its panel', async () => {
    await draw(of(f.threads.gate, 'gate'))
    expect(text()).toContain('· answered: problemsee it')
    const m = of(f.threads.gate, 'gate_answered')
    await draw({ ...m, attachments: [{ id: 'f1', name: 'blank.png', mime: 'image/png', size: 1 }] })
    expect(card().querySelector('[data-head-line]')!.textContent).toBe('i1#3· answered: problemsee it')
    expect(text()).not.toContain('the page is blank')
    expect(host.querySelector('[data-files]')).toBeNull()
    // With options: the words of the one picked, drawn as text; "None of these" as such. Its kind is a decision's, not a design's.
    const asked = of(f.threads.gate, 'gate')
    const which = (picked?: string) => ({ ...asked, record: { ...asked.record!, task: { ...asked.record!.task!, subkind: 'decide', choice: true, result: 'answered' as const, picked } } })
    await draw(which('Now, **with** <b>this</b> build'))
    expect(text()).toContain('Decision: ')
    expect(text()).toContain('· answered: Now, **with** <b>this</b> buildsee it')
    await draw(which())
    expect(text()).toContain('· answered: None of thesesee it')
    await draw(m)
    await click('see it')
    expect(moved.pop()).toEqual({ project: m.project, task: { id: m.record!.id, intent: m.place.channel.id, root: m.place.root } })
  })
})

it("a finding: its name and state in one line, with a link to it in its review's panel, where its text is", async () => {
  const m = of(f.threads.review, 'finding')
  await draw(m)
  expect(text()).toContain('P1-1· open')
  expect(text()).not.toContain('it breaks')
  await click('see the finding')
  expect(moved.pop()).toEqual({ project: m.project, task: { id: m.record!.finding!.task, intent: m.place.channel.id, root: m.place.root, finding: m.record!.id } })
})

it('an addition to a finding: to which, with the same link, and its words in the panel', async () => {
  const m = of(f.threads.review, 'finding_noted')
  await draw(m)
  expect(text()).toContain('An addition to P1-1see the finding')
  expect(text()).not.toContain('and here')
  await click('see the finding')
  expect(moved.pop()).toEqual({ project: m.project, task: { id: m.record!.finding!.task, intent: m.place.channel.id, root: m.place.root, finding: m.record!.id } })
})

it("the notice in a fix's thread that its cause was added to leads to the review with the review's own thread", async () => {
  const m = of(f.threads.review, 'finding_noted')
  await draw({ ...m, author: { kind: 'system' } })
  await click('see the finding')
  expect(moved.pop()).toEqual({ project: m.project, task: { id: m.record!.finding!.task, intent: m.place.channel.id, root: undefined, finding: m.record!.id } })
})

it('a gate put before a task: which, what it asks, and the way to its panel', async () => {
  const m = of(f.threads.waits, 'gate')
  const task = m.record!.task!
  await draw({ ...m, record: { ...m.record!, kind: 'task_held' } })
  expect(card().querySelector('[data-head-line]')!.textContent).toBe(`i1#${task.no}Manual step: ${task.title}· put before this tasksee it`)
  await click('see it')
  expect(moved.pop()).toMatchObject({ project: m.project, task: { id: task.id } })
})

it('something added to a task, and one no longer needed: which, with the way to its panel', async () => {
  for (const [kind, words] of [['task_noted', 'something was added to what it asks'], ['task_dropped', 'no longer needed']] as const) {
    const m = of(f.threads.done, kind)
    await draw(m)
    expect(text()).toContain(`· ${words}`)
    expect(text()).not.toContain('The user')
    await click('see it')
    expect(moved.pop()).toMatchObject({ project: m.project, task: { id: m.record!.task!.id } })
  }
})

it("the user's decision on a finding: on which, with the same link", async () => {
  await draw(of(f.threads.review, 'finding_decided'))
  expect(text()).toContain('You decided on P1-1see the finding')
})

it("a line's and a team's handoff: what it is, and its text", async () => {
  await draw(of(f.threads.second, 'line'))
  expect(text()).toContain("A line closed; its handoff:the line's handoff")
  await draw(of(f.threads.second, 'team'))
  expect(text()).toContain("The team finished; its handoff:the team's handoff")
})

it("a merge asked and ended: the service's line and a link to the project's merges", async () => {
  for (const k of ['merge_request', 'merge_result'] as const) {
    const m = of(f.threads.second, k)
    await draw(m)
    expect(text()).toContain(m.text)
    await click('merges')
    expect(moved.pop()).toEqual({ kind: 'project', project: m.project, view: 'merges' })
  }
})

describe("a merge without the user's yes", () => {
  it.each([
    ['en', 'In main without your yes: commit 3f9c2a71, the change of line feat/x, seen on machine shop-server.'],
    ['zh-CN', '没经你同意就进了 main：提交 3f9c2a71，线 feat/x 的改动，在机器 shop-server 上看到的。'],
    ['ja', 'あなたの同意なしで main に入っています：コミット 3f9c2a71。ライン feat/x の変更で、マシン shop-server で確認しました。'],
  ])('is said in %s', async (lang, words) => {
    const previous = i18n.language
    await i18n.changeLanguage(lang)
    try {
      await draw(foundMerged(found))
      expect(text()).toContain(words)
      expect(text()).not.toContain("the service's line")
    } finally {
      await i18n.changeLanguage(previous)
    }
  })

  it('is drawn as text: a name is no Markdown, and hides nothing', async () => {
    await draw(foundMerged({ ...found, base: 'a`b`', machine: '**shop**\u202e' }))
    expect(text()).toContain('In a`b` without your yes: commit 3f9c2a71, the change of line feat/x, seen on machine **shop**⟨U+202E⟩.')
  })

  it("is the service's line when its facts are not there, as text too", async () => {
    await draw({ ...foundMerged(), text: 'line 2, seen on machine **shop**\u202e' })
    expect(text()).toContain('line 2, seen on machine **shop**⟨U+202E⟩')
  })
})

it("an intent ended, an agent's event, a to-do started: the service's line, and where it leads", async () => {
  await draw(of(f.threads.third, 'intent'))
  expect(text()).toContain('The intent is abandoned.')
  const a = f.needs.messages.items.find(m => m.record?.kind === 'agent')!
  await draw(a)
  await click('open the agent')
  expect(moved.pop()).toEqual({ kind: 'project', project: a.project, view: 'manager' })
  await draw(f.todo)
  expect(text()).toContain('started the to-do “share notes”')
  await click('open the intent')
  expect(moved.pop()).toEqual({ kind: 'intent', project: f.todo.project, intent: f.todo.record!.todo!.intent })
})

it("an agent's event is said by its kind and values, its answers not given beside it; one from before them as it was written", async () => {
  const a = f.needs.messages.items.find(m => m.record?.kind === 'agent')!
  const said = async (notice?: Omit<AgentNotice, 'agent'>) => {
    await draw({ ...a, record: { ...a.record!, notice: notice && { agent: a.record!.id, ...notice } } })
    return text()
  }
  expect(await said({ event: { kind: 'stopped', why: { kind: 'process_gone' } } })).toMatch(/^Agent .* stopped: its process is gone\./)
  expect(await said({ event: { kind: 'started_again', generation: 3 } })).toContain('is being started again (start number 3)')
  expect(await said({ event: { kind: 'did_not_start' } })).toContain('could not start')
  expect(await said({ event: { kind: 'keeps_stopping', times: 5 } })).toContain('5 times in a row')
  expect(await said({ event: { kind: 'out_of_quota' } })).toContain('out of quota')
  expect(await said({ event: { kind: 'closed', left: [] } })).toContain('was closed.')
  expect(await said({ event: { kind: 'closed', left: [41, 42] } })).toContain('was closed; still running: 41, 42.')
  const both = await said({ event: { kind: 'did_not_start' }, answers: [{ message: 'm1', gate: 'g1', task: 't1' }] })
  expect(both).toContain('could not start. Your answer to g1, put before t1, may not have reached its agent.')
  expect(await said({ answers: [{ message: 'm1', gate: 'g1', task: 't1' }] })).toMatch(/^Your answer to g1/)
  expect(await said()).toContain('stopped: its process is gone')
})

it('something that did not get through: what it was, to whom, how it ended, and where it is', async () => {
  const notices = f.threads.failed.filter(m => m.record?.kind === 'delivery_failed')
  const [message, stop, answer] = notices.map(m => m)
  await draw(message!)
  expect(text()).toContain('A message did not get through to worker-9')
  expect(text()).toContain('did not take effect: the harness refused it')
  await click('go to it')
  expect(moved.pop()).toMatchObject({ place: message!.place, id: message!.record!.id })
  await draw(stop!)
  expect(text()).toContain('not delivered: that turn has ended')
  expect([...card().querySelectorAll('button')].some(b => b.textContent === 'go to it')).toBe(false)
  await draw(answer!)
  expect(text()).toContain('not delivered: the request has ended')
  await click('go to it')
  expect(moved.pop()).toMatchObject({ place: answer!.place, id: answer!.record!.failed!.card })
})

it('a record kind the page does not know is a fault, never an empty card (P3-1)', async () => {
  const { renderToString } = await import('react-dom/server')
  const { Card } = await import('./Card')
  const known = f.threads.done.find(m => m.record !== null)!
  const unknown = { ...known, record: { ...known.record!, kind: 'renamed_by_the_service' as RecordKind } }
  const errors = vi.spyOn(console, 'error').mockImplementation(() => {})
  expect(() => renderToString(<Card m={unknown as Parameters<typeof Card>[0]['m']} />)).toThrow(/renamed_by_the_service/)
  errors.mockRestore()
})

describe('a schedule’s cards', () => {
  const delivery = (over: object) => ({ kind: 'message', agent: worker.agent, word: 'not_delivered', reason: null, beside: null, since: null, take_back: null, ...over })

  it('a run: the instruction without what workriver says to the manager, also once it is read whole', async () => {
    full.mockResolvedValueOnce({ message: { text: `${PARAGRAPH}Read the issues, all of them.` } })
    await draw(scheduled({ text: `${PARAGRAPH}Read the`, long: true }))
    expect(text()).toContain('Scheduled instruction you put in force')
    expect(text()).toContain('Read the')
    expect(text()).not.toContain('Answer once')
    await click('show all')
    await vi.waitFor(() => expect(text()).toContain('all of them'))
    expect(text()).not.toContain('Answer once')
    await draw(scheduled({ id: 'm2' }))
    expect(text()).toContain('Read the issues. The instruction: again')
    // Without the line that ends workriver's words, all of it as it came.
    await draw(scheduled({ id: 'm3', text: 'Scheduled instruction put in force by the user', long: true }))
    expect(text()).toMatch(/Scheduled instruction you put in force.*Scheduled instruction put in force by the user/)
  })

  it.each([
    [{ take_back: 'asked' }, 'take-back asked'],
    [{ word: 'in_progress', take_back: 'too_late' }, 'came too late'],
    [{ word: 'taken_back', take_back: null }, 'taken back'],
  ])('a run that was asked back says so, with nothing to press', async (over, word) => {
    await draw(scheduled({ delivery: delivery(over) }))
    expect(card().querySelector('[data-take-back]')!.textContent).toBe(`· ${word}`)
    expect([...card().querySelectorAll('button')].map(b => b.textContent)).not.toContain('take back')
  })

  it.each([['proposed', 'Waits for your answer', 'answer it'], ['active', 'Accepted', 'see it'], ['deleted', 'Accepted', 'see it'], ['declined', 'Declined', 'see it'], ['outdated', 'Replaced', 'see it']])('a suggestion that is %s', async (state, word, link) => {
    moved.length = 0
    await draw(suggestion(state))
    expect(text()).toContain(`Suggests a scheduled instruction· ${word}`)
    expect(text()).toContain('It helps.')
    await click(link)
    expect(moved).toEqual([{ schedule: 's1', project: 'p' }])
  })

  it('workriver’s word on the answer is its sentence', async () => {
    await draw(answered)
    expect(text()).toContain('The user accepted your suggested schedule.')
    expect(text()).not.toContain('Suggests')
  })
})
