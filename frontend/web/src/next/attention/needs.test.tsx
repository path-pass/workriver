// "Needs you" (page.md 7.2), drawn from the answers the service gave in its own tests
// (__fixtures__/needs.json, from tests/entry.rs): `waits`, the answer of
// `what_waits_for_the_user_is_read_in_one_answer` (a gate, the unread messages over two pages,
// an expired sign-in) with the unread pages after it; `asks`, the answer while the fake harness
// waits on a file request as the Codex adapter writes it. Each row's action writes the target
// it shows; a click on its head opens it where it is; a new row sounds and notifies.
import { act, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Live } from '../api/live'
import type { Message, Needs as Answer } from '../api/messages'
import type { Machine, ProjectList } from '../api/wire'
import { LiveContext, type LiveRead } from '../api/useLive'
import { OrderContext, useOrder } from '../app/order'
import { ShowWork } from '../app/showConversation'
import { Outboxes, OutboxesContext } from '../chat/outbox'
import type { Answers } from '../intents/detail/answers'
import { SharedProjects } from '../projects/shared'
import cards from '../chat/cards/__fixtures__/cards.json'
import fx from './__fixtures__/needs.json'
import { Needs } from './Needs'
import { useNeedsNews } from './news'
import { SharedNeeds, useNeeds, useNeedsRead, type AllNeeds } from './shared'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

type Page = { items: Message[]; next?: string; names?: AllNeeds['names'] }
// The projects were captured before their rows carried `manager_agent` and `ended`, which
// "needs you" does not read: what it reads of them is as the service wrote it.
const f = fx as unknown as {
  waits: { first: Answer; pages: Page[]; machines: { items: Machine[]; this: string }; projects: ProjectList }
  asks: { needs: Answer; projects: ProjectList; card: { message: Message } }
}

const { svc, record } = vi.hoisted(() => {
  const svc = { calls: [] as unknown[][], needs: null as unknown, pages: [] as unknown[], messageFails: false, messageHeld: undefined as Promise<void> | undefined }
  /** A call of the service the test answers, recorded with what it was asked. */
  const record =
    (name: string, answer: (...a: unknown[]) => unknown = () => ({})) =>
    async (...a: unknown[]) => {
      svc.calls.push([name, ...a])
      return answer(...a)
    }
  return { svc, record }
})
vi.mock('../api/calls', () => ({
  needs: record('needs', () => svc.needs),
  unreadAll: record('unreadAll', () => svc.pages.shift()),
  machines: record('machines', () => f.waits.machines),
  message: record('message', async () => {
    await svc.messageHeld
    if (svc.messageFails) throw new Error('not read')
    return f.asks.card
  }),
  answerApproval: record('answerApproval'),
  approvalRequest: record('approvalRequest'),
}))
vi.mock('../api/conversation', () => ({ markRead: record('markRead') }))
const moved: unknown[] = []
// Where a message is, and what stays beside it: route.test.ts.
vi.mock('../app/route', async orig => ({ ...(await orig<object>()), go: (a: unknown) => void moved.push(a), goToView: (a: unknown) => void moved.push(a), goToMessage: (m: Message, own?: string) => void moved.push({ message: m.id, own }), goToAnswer: (page: object, o?: object) => void moved.push({ page, ...o }), goToSchedule: (project: string, schedule: string) => void moved.push({ project, schedule }) }))
/** Holds the reads of a message until the answer is called. */
function holdMessages() {
  let letGo!: () => void
  svc.messageHeld = new Promise(ok => (letGo = ok))
  return () => act(async () => {
    letGo()
    await new Promise(ok => setTimeout(ok))
  })
}
/** The user moves the page elsewhere, as the browser tells it. */
const move = () => act(() => {
  window.history.pushState(null, '', '/elsewhere')
  window.dispatchEvent(new PopStateEvent('popstate'))
})
const told = vi.hoisted(() => ({ notified: [] as unknown[][], played: [] as unknown[][], closed: [] as string[], wanted: true }))
vi.mock('@/attention/notice', () => ({
  notifyWanted: () => told.wanted,
  // A notification shown, as the browser's: it can be closed.
  notify: (...a: unknown[]) => {
    told.notified.push(a)
    return { close: () => void told.closed.push(a[2] as string) }
  },
}))
vi.mock('@/attention/sound', async orig => {
  const real = await orig<typeof import('@/attention/sound')>()
  // The real "which rows are new", without the sound itself.
  const rowPlayer = () => {
    const step = real.rowSound()
    return async (rows: { key: string; once: string }[], wanted: boolean) => {
      const once = step(rows, wanted)
      if (once.length) told.played.push(once)
      return once.length > 0
    }
  }
  return { ...real, soundWanted: () => told.wanted, rowPlayer }
})

beforeAll(async () => {
  await import('@/content/Markdown')
})
let host: HTMLDivElement, root: Root
const shown = vi.fn()
beforeEach(() => {
  on = { sent: {}, listed: true }
  shown.mockClear()
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  svc.calls.splice(0)
  svc.messageFails = false
  svc.messageHeld = undefined
  localStorage.clear()
  window.history.replaceState(null, '', '/')
  moved.splice(0)
  told.notified.splice(0)
  told.played.splice(0)
  told.closed.splice(0)
  told.wanted = true
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

/** The answer the page's one read makes of `first` and the pages after it. */
const all = (first: Answer, pages: Page[]): AllNeeds => ({
  project_titles: first.project_titles,
  gates: first.gates,
  approvals: first.approvals,
  questions: first.questions ?? [],
  rules: first.rules ?? [],
  stopped: first.stopped ?? [],
  leads: first.leads ?? [],
  managers: first.managers ?? [],
  findings: first.findings ?? [],
  sign_in: first.sign_in,
  quota: first.quota ?? [],
  cut_off: first.cut_off ?? [],
  failing: first.failing,
  messages: [...first.messages.items, ...pages.flatMap(p => p.items)],
  names: Object.assign({}, first.messages.names, ...pages.map(p => p.names)),
})
const waits = () => all(f.waits.first, f.waits.pages)
const asks = () => all(f.asks.needs, [])

let live: Live
function frame(children: ReactNode, projects = f.waits.projects) {
  live = new Live({ hidden: () => false }, () => 0)
  return (
    <LiveContext.Provider value={live}>
      <TooltipProvider>
        <SharedProjects.Provider value={{ data: projects, error: undefined, retry: () => {} }}><ShowWork.Provider value={shown}>{children}</ShowWork.Provider></SharedProjects.Provider>
      </TooltipProvider>
    </LiveContext.Provider>
  )
}
/** What the page is of (App.tsx), and the answers given in it. */
let on: { of?: string; sent: Record<string, { delivery: { step: string } }>; listed: boolean }
const outboxes = new Outboxes()
function Shell() {
  const order = useOrder(useNeeds().data, { sent: on.sent, drafts: new Map() } as unknown as Answers, on.of)
  return <OrderContext.Provider value={order}>{on.listed && <Needs />}</OrderContext.Provider>
}
const draw = (n: AllNeeds, projects = f.waits.projects) =>
  act(async () => root.render(frame(<SharedNeeds.Provider value={{ data: n, error: undefined, retry: () => {} }}><OutboxesContext.Provider value={outboxes}><Shell /></OutboxesContext.Provider></SharedNeeds.Provider>, projects)))
const group = (k: string) => host.querySelector(`[data-group="${k}"]`)
const rows = (k: string) => [...host.querySelectorAll(`[data-row="${k}"]`)]
const head = (r: Element) => r.querySelector('button')!
const button = (r: Element, label: string) => [...r.querySelectorAll('button')].find(b => b.textContent === label)!

describe('the groups and their rows (7.2)', () => {
  it('four groups at most, in their order, each head counting its rows; the messages in the order given', async () => {
    const n = waits()
    await draw(n)
    expect([...host.querySelectorAll('[data-group]')].map(g => g.getAttribute('data-group'))).toEqual(['blocking', 'machines', 'messages'])
    expect(group('blocking')!.querySelector('h3')!.textContent).toBe('Blocking 1')
    expect(group('messages')!.querySelector('h3')!.textContent).toBe(`Messages ${n.messages.length}`)
    expect(group('machines')!.querySelector('h3')!.textContent).toBe('Machines 1')
    expect(rows('message').map(r => r.querySelector('.title')!.textContent)).toEqual(n.messages.map(m => m.text.split('\n')[0]))
    // Opened again (while open, what arrives waits behind "N new").
    await act(async () => root.render(<></>))
    await draw(asks(), f.asks.projects)
    expect(rows('approval')).toHaveLength(1)
    expect(group('blocking')!.querySelector('h3')!.textContent).toBe(`Blocking ${1 + asks().gates.length}`)
  })

  it("workriver's notice of an agent is said by its kind and values, the agent by its name", async () => {
    const n = waits()
    const m = { ...n.messages[0]!, author: { kind: 'system' as const }, record: { kind: 'agent' as const, id: 'a9', notice: { agent: 'a9', event: { kind: 'stopped' as const, why: { kind: 'process_gone' as const } } } } }
    await draw({ ...n, messages: [m], names: { ...n.names, a9: { kind: 'agent', name: 'manager' } as never } })
    expect(rows('message')[0]!.querySelector('.title')!.textContent).toBe('Agent manager stopped: its process is gone.')
  })

  it("a merge without the user's yes is said in the page's words, and settled by \"mark read\"", async () => {
    const n = waits()
    const merged = { line: 2, branch: 'feat/x', commit: '3f9c2a7184d05be6c1f7a90be2d4416f0c83d5a9', base: 'main', machine: 'shop-server' }
    const m = { ...n.messages[0]!, author: { kind: 'system' as const }, record: { kind: 'found_merged' as const, id: 'l2', merged } }
    await draw({ ...n, messages: [m] })
    const r = rows('message')[0]!
    expect(r.querySelector('.title')!.textContent).toBe('In main without your yes: commit 3f9c2a71, the change of line feat/x, seen on machine shop-server.')
    await act(async () => button(r, 'mark read').click())
    expect(svc.calls).toContainEqual(['markRead', { channel: m.place.channel.kind, id: m.place.channel.id, root: m.place.root ?? undefined }, m.pos])
  })

  it('nothing waits: it says so', async () => {
    await draw({ gates: [], approvals: [], questions: [], rules: [], messages: [], stopped: [], leads: [], managers: [], findings: [], sign_in: [], quota: [], cut_off: [], project_titles: {}, names: {} })
    expect(host.textContent).toBe('Nothing needs you.')
  })

  it('a gate: its name, title, how long; it leads to its page, "needs you" staying beside it, and holds no answer', async () => {
    const all = waits()
    const g = f.waits.first.gates[0]!
    await draw({ ...all, gates: [{ ...g, subkind: 'deploy' }, ...all.gates.slice(1)] })
    const r = rows('gate')[0]!
    expect(head(r).textContent).toContain(`${g.name} Manual deploy ${g.title}`)
    expect(head(r).querySelector('.lucide-rocket')).not.toBeNull()
    expect(r.querySelector('.age')!.textContent).toMatch(/\d/)
    expect(r.querySelectorAll('button, textarea, input')).toHaveLength(1)
    await act(async () => head(r).click())
    expect(moved).toEqual([{ page: expect.objectContaining({ project: g.project, intent: g.intent, task: g.task, card: g.card }), right: 'needs' }])
    expect(shown).toHaveBeenCalledOnce()
  })

  it('a merge gate: what it is, and the commit it asks about; the other gates have none', async () => {
    const all = waits()
    const g = f.waits.first.gates[0]!
    await draw({ ...all, gates: [{ ...g, subkind: 'merge', commit: '3f9c2a7184d05be6c1f7a90be2d4416f0c83d5a9' }, { ...g, task: 'g2', subkind: 'deploy' }] })
    const [merge, deploy] = rows('gate')
    expect(head(merge!).textContent).toContain(`${g.name} Merge ${g.title}`)
    expect(head(merge!).querySelector('.lucide-git-merge')).not.toBeNull()
    expect(head(merge!).querySelector('[data-commit]')!.textContent).toBe('3f9c2a71')
    expect(deploy!.querySelector('[data-commit]')).toBeNull()
  })

  it('a message to you: its author and place by name, its first line; "mark read" names its conversation and its position', async () => {
    const n = waits()
    await draw(n)
    const k = n.messages.findIndex(m => m.author.kind === 'agent')
    const m = n.messages[k]!
    const r = rows('message')[k]!
    const author = n.names[(m.author as { agent: string }).agent] as { name: string }
    const place = n.names[m.place.channel.id] as { name: string }
    expect(head(r).textContent).toContain(author.name)
    expect(head(r).textContent).toContain(place.name)
    await act(async () => button(r, 'mark read').click())
    expect(svc.calls).toContainEqual(['markRead', { channel: m.place.channel.kind, id: m.place.channel.id, root: m.place.root ?? undefined }, m.pos])
    await act(async () => head(r).click())
    expect(moved).toEqual([{ page: { project: m.project, intent: m.place.channel.id, card: m.id, thread: m.place.root ?? undefined }, right: 'needs' }])
    expect(shown).toHaveBeenCalledOnce()
  })

  it('an expired sign-in: the machine by its name, the harness, how many agents; no control; its head opens the machine', async () => {
    await draw(waits())
    const s = f.waits.first.sign_in[0]!
    const machine = f.waits.machines.items.find(x => x.id === s.machine)!
    const r = rows('sign_in')[0]!
    await vi.waitFor(() => expect(head(r).textContent).toContain(`${s.harness}'s sign-in expired on ${machine.name}`))
    expect(head(r).textContent).toContain(`${s.agents} agents`)
    expect(r.querySelectorAll('button')).toHaveLength(1)
    await act(async () => head(r).click())
    expect(moved).toEqual([{ kind: 'machines', machine: s.machine, right: 'needs' }])
  })

  it('expired sign-ins, however many: the machines are read once, and once more when they change', async () => {
    const s = f.waits.first.sign_in[0]!
    await draw({ ...waits(), sign_in: [s, { ...s, harness: 'claude' }] })
    expect(rows('sign_in')).toHaveLength(2)
    const read = () => svc.calls.filter(c => c[0] === 'machines').length
    await vi.waitFor(() => expect(read()).toBe(1))
    await act(async () => live.notice({ kinds: ['projects'] }))
    await vi.waitFor(() => expect(read()).toBe(2), { timeout: 3000 })
  })

  it('a quota used up: the machine by its name, the harness as it is called there, how many agents wait; no control; its head opens the machine', async () => {
    const s = f.waits.first.sign_in[0]!
    const machine = f.waits.machines.items.find(x => x.id === s.machine)!
    const since_ms = Date.now() - 125 * 60_000
    await draw({ ...none(), quota: [{ ...s, since_ms, agents: 1 }, { ...s, harness: 'claude', agents: 3 }] })
    expect(rows('sign_in')).toHaveLength(0)
    expect(group('machines')!.querySelector('h3')!.textContent).toBe('Machines 2')
    const [other, r] = rows('quota')
    await vi.waitFor(() => expect(head(r!).textContent).toContain(`${s.harness}'s quota is used up on ${machine.name}`))
    expect(head(r!).textContent).toContain('1 agent waiting')
    expect(head(r!).textContent).toContain('Goes on by itself once the quota is back.')
    expect(r!.querySelector('.age')!.textContent).toBe('2h')
    expect(head(other!).textContent).toContain(`claude's quota is used up on ${machine.name}`)
    expect(head(other!).textContent).toContain('3 agents waiting')
    expect(r!.querySelectorAll('button')).toHaveLength(1)
    await act(async () => head(r!).click())
    expect(moved).toEqual([{ kind: 'machines', machine: s.machine, right: 'needs' }])
    // Back while the list is open: what was so of the agents that waited is not said beside it.
    await draw(none())
    expect(rows('quota')[0]!.textContent).toContain('no longer waits')
    expect(rows('quota')[0]!.textContent).not.toMatch(/agents? waiting|Goes on by itself/)
  })

  it('the service keeps failing inside: one fixed line, and where its log is; no control; its head opens the machine the service runs on', async () => {
    await draw({ ...none(), failing: { machine: 'm1', since_ms: Date.now() - 125 * 60_000 } })
    expect(group('machines')!.querySelector('h3')!.textContent).toBe('Machines 1')
    const [r] = rows('failing')
    expect(head(r!).querySelector('.title')!.textContent).toBe('An internal part of workriver keeps failing. See the log.')
    expect(head(r!).textContent).toContain('journalctl --user -u workriver-data')
    expect(r!.querySelector('.age')!.textContent).toBe('2h')
    expect(r!.querySelectorAll('button')).toHaveLength(1)
    await act(async () => head(r!).click())
    expect(moved).toEqual([{ kind: 'machines', machine: 'm1', right: 'needs' }])
    await draw(none())
    expect(rows('failing')[0]!.textContent).toContain('no longer waits')
  })

  it('a request: its agent, what it asks; its head opens its page at once, and reads nothing for it', async () => {
    const n = asks()
    await draw(n, f.asks.projects)
    const a = n.approvals[0]!
    const r = rows('approval')[0]!
    expect(head(r).textContent).toContain(`${a.agent_name} asks to change a file`)
    await act(async () => head(r).click())
    expect(moved).toEqual([{ page: { project: a.project, intent: a.intent ?? undefined, card: a.approval.card }, right: 'needs' }])
    expect(shown).toHaveBeenCalledOnce()
    expect(svc.calls.filter(c => c[0] === 'message')).toEqual([])
  })

  it('a message that has its answer elsewhere: a suggested schedule leads to the schedules, a merge without the user’s yes to the conversation', async () => {
    const n = waits(), m = n.messages[0]!
    const merged = { line: 2, branch: 'feat/x', commit: '3f9c2a7184d05be6c1f7a90be2d4416f0c83d5a9', base: 'main', machine: 'shop-server' }
    await draw({ ...n, messages: [
      { ...m, record: { kind: 'schedule_suggestion', id: 's1', schedule: { state: 'proposed' } } as Message['record'] },
      { ...m, id: 'm2', record: { kind: 'found_merged', id: 'l2', merged } },
    ] })
    const [schedule, merge] = rows('message')
    await act(async () => head(schedule!).click())
    expect(moved.splice(0)).toEqual([{ project: m.project, schedule: 's1' }])
    expect(shown).toHaveBeenCalledOnce()
    await act(async () => head(merge!).click())
    expect(moved).toEqual([{ message: 'm2' }])
    expect(shown).toHaveBeenCalledOnce()
  })

  const none = () => ({ ...waits(), gates: [], messages: [], sign_in: [] })
  it.each([[false, 'i14#3: worker-2 stopped 2h ago without delivering'], [true, 'i14#3: worker-2 is gone']])('a worker that stopped without delivering (gone: %s): its task, and it leads to its panel', async (gone, said) => {
    const s = { task: 't3', name: 'i14#3', title: 'Build it', intent: 'i14', project: 'p', agent: 'w', agent_name: 'worker-2', gone, since_ms: Date.now() - 125 * 60_000 }
    await draw({ ...none(), stopped: [s] })
    expect(head(rows('stopped')[0]!).textContent).toContain(`${said}p / Build it`)
    expect(rows('stopped')[0]!.querySelectorAll('button')).toHaveLength(1)
    await act(async () => head(rows('stopped')[0]!).click())
    expect(moved).toEqual([{ kind: 'intent', project: 'p', intent: 'i14', task: 't3', right: 'needs' }])
    expect(shown).toHaveBeenCalledOnce()
  })

  it('a review whose findings are the user’s to decide: how many of each level, how many suggested, and it leads to the first', async () => {
    const x = { task: 't9', name: 'i14#9', title: 'Read \u202Eit', blind: true, intent: 'i1', project: 'p', open: [1, 0, 2] as [number, number, number], suggested: 2, finding: 'f1', since: '2026-12-26T10:00:00Z' }
    await draw({ ...none(), findings: [x] })
    const r = rows('findings')[0]!
    expect(group('decisions')!.querySelector('h3')!.textContent).toBe('Decisions 1')
    expect(head(r).textContent).toContain('i14#9 Read')
    expect(head(r).textContent).not.toContain('\u202E')
    expect(head(r).textContent).toContain('P1 1 · P3 2')
    expect(head(r).textContent).toContain('2 with an agent suggestion')
    expect(r.querySelectorAll('button')).toHaveLength(1)
    await act(async () => head(r).click())
    expect(moved).toEqual([{ kind: 'intent', project: 'p', intent: 'i1', task: 't9', finding: 'f1', right: 'needs' }])
  })

  it('an intent whose teamlead does not run: the left column’s word for why, and it leads to its agents', async () => {
    const lead = { intent: 'i14', no: 14, title: 'Limits', project: 'p', shown: { word: 'teamlead_closed' as const, by: { kind: 'user' as const } }, tries: null, since_ms: 1 }
    await draw({ ...none(), leads: [lead, { ...lead, intent: 'i15', no: 15, shown: { word: 'start_failed', reason: { kind: 'harness_not_added', agent: 'lead', machine: 'Studio', harness: 'codex' } }, since_ms: 2 }] })
    expect(group('seats')!.querySelector('h3')!.textContent).toBe('Managers and teamleads 2')
    expect(rows('lead').map(r => head(r).querySelector('.title')!.textContent)).toEqual(['i14: its teamlead is not running', 'i15: its teamlead is not running'])
    expect(rows('lead').map(r => head(r).querySelector('.meta')!.textContent)).toEqual(['Teamlead closed by youp / Limits', 'Start failed: codex has not been added on Studiop / Limits'])
    await act(async () => head(rows('lead')[0]!).click())
    expect(moved).toEqual([{ kind: 'intent', project: 'p', intent: 'i14', view: 'agents', right: 'needs' }])
  })

  it('a teamlead and a manager that are not started again: how many times each stopped, why at the last, and where each is', async () => {
    const lead = { intent: 'i14', no: 14, title: 'Limits', project: 'p', shown: { word: 'stuck' as const, lead: 'stopped' as const, reason: { kind: 'reported' as const, text: 'exited' } }, tries: 5, since_ms: 2 }
    await draw({ ...none(), project_titles: { p: 'Harbor' }, leads: [lead], managers: [{ project: 'p', reason: { kind: 'process_gone' }, tries: 5, since_ms: 1 }] })
    expect(group('seats')!.querySelector('h3')!.textContent).toBe('Managers and teamleads 2')
    const [m, l] = [rows('manager')[0]!, rows('lead')[0]!]
    expect([m, l].map(r => head(r).querySelector('.title')!.textContent)).toEqual(['Harbor: its manager stopped 5 times in a row and is not started again', 'i14: its teamlead stopped 5 times in a row and is not started again'])
    expect([m, l].map(r => head(r).querySelector('.meta')!.textContent)).toEqual(['stopped: its process is gone', 'Stopped: the program reported: exitedHarbor / Limits'])
    await act(async () => head(m).click())
    expect(moved).toEqual([{ kind: 'project', project: 'p', view: 'manager', right: 'needs' }])
  })

  it('a group folds by its heading, and stays so in this browser', async () => {
    const n = waits()
    await draw(n)
    await act(async () => group('messages')!.querySelector<HTMLButtonElement>('h3 button')!.click())
    expect(rows('message')).toHaveLength(0)
    expect(group('messages')!.querySelector('h3')!.textContent).toBe(`Messages ${n.messages.length}`)
    await act(async () => root.render(<></>))
    await draw(n)
    expect([rows('message').length, rows('gate').length]).toEqual([0, 1])
  })

  it('a request is answered on its card only: its row offers no option of any kind (page.md 17 P4)', async () => {
    // Every kind as the service wrote it (cards.json), and the reviewer's command: what runs
    // after the spaces is past a one-line row, so an "accept" under it would answer what was
    // not shown.
    const asked = (cards as unknown as { asks: Record<string, { card: { record: { approval: Answer['approvals'][number]['approval'] } } }> }).asks
    const pending = Object.values(asked).map(k => k.card.record.approval)
    const hidden = { ...asked.command!.card.record.approval, id: 'hidden', summary: `echo ok;${' '.repeat(200)}; rm -rf ~/x` }
    const row = asks().approvals[0]!
    await draw({ ...asks(), approvals: [...pending, hidden].map(approval => ({ ...row, approval })) }, f.asks.projects)
    expect(rows('approval')).toHaveLength(pending.length + 1)
    for (const r of rows('approval')) {
      expect(r.querySelectorAll('button'), r.textContent!).toHaveLength(1)
      expect(r.querySelector('form, input, textarea, [data-options]')).toBeNull()
    }
  })
})

describe('a row dealt with stays in its place until the list is opened again (P2-1)', () => {
  it('a message marked read stays in its place, read, until the list is opened again', async () => {
    const n = waits()
    const [m0, m1] = n.messages
    await draw(n)
    await act(async () => button(rows('message')[0]!, 'mark read').click())
    await draw({ ...n, messages: n.messages.slice(1) })
    const [first, next] = rows('message')
    expect(first!.getAttribute('data-id')).toBe(m0!.id)
    expect(first!.querySelectorAll('button')).toHaveLength(1)
    expect(first!.textContent).toContain('marked read here')
    expect(next!.getAttribute('data-id')).toBe(m1!.id)
  })

  it('a gate answered while two messages are below: it stays, settled, with no action; the messages do not move (P2-3)', async () => {
    const n = waits()
    const two = { ...n, sign_in: [], messages: n.messages.slice(0, 2) }
    await draw(two)
    const order = () => [...host.querySelectorAll('[data-row]')].map(r => r.getAttribute('data-id'))
    const before = order()
    await draw({ ...two, gates: [] })
    expect(order()).toEqual(before)
    const [gate] = rows('gate')
    expect(gate!.textContent).toContain('no longer waits')
    expect(head(gate!).hasAttribute('data-kind'), 'nothing is left to do: no ground of its own').toBe(false)
    expect(gate!.querySelectorAll('button')).toHaveLength(1)
    expect(group('blocking')!.querySelector('h3')!.textContent).toBe('Blocking 0')
    // Opened again: only what waits.
    await act(async () => root.render(<></>))
    await draw({ ...two, gates: [] })
    expect(rows('gate')).toHaveLength(0)
  })

  it('a message read elsewhere stays in its place too, settled, until the list is opened again', async () => {
    const n = waits()
    await draw(n)
    await draw({ ...n, messages: n.messages.slice(1) })
    expect(rows('message').map(r => r.getAttribute('data-id'))).toEqual(n.messages.map(m => m.id))
    expect(rows('message')[0]!.textContent).toContain('no longer waits')
  })
})

describe('the page that is open, in the list (5.4)', () => {
  const held = { delivery: { step: 'pending' } }
  const three = () => {
    const n = waits(), g = n.gates[0]!
    return { ...n, approvals: [], sign_in: [], gates: ['g1', 'g2', 'g3'].map(task => ({ ...g, task })), messages: n.messages.slice(0, 1) }
  }

  it('its row has the picked mark, and is the current one; the next has an outline, which is not heard', async () => {
    on.of = 'g1'
    await draw(three())
    const [one, two] = rows('gate')
    expect([one!.querySelector('.picked') !== null, head(one!).getAttribute('aria-current')]).toEqual([true, 'page'])
    expect(host.querySelectorAll('.picked, [aria-current]')).toHaveLength(2)
    expect(host.querySelector('[data-next]')).toBeNull()
    const heard = two!.textContent
    on.sent = { g1: held }
    await draw(three())
    expect(two!.querySelector('[data-next]')).not.toBeNull()
    expect(host.querySelectorAll('[data-next]')).toHaveLength(1)
    expect(two!.textContent).toBe(heard)
    expect(two!.querySelector('[aria-current], [aria-label]')).toBeNull()
  })

  it('the row of an answer that is held is quiet, without a word; taken back, it is as before', async () => {
    await draw(three())
    const before = rows('gate')[1]!.innerHTML
    on.sent = { g2: held }
    await draw(three())
    const [, two, last] = rows('gate')
    expect([head(two!).hasAttribute('data-kind'), head(last!).hasAttribute('data-kind')]).toEqual([false, true])
    expect(two!.querySelector('[data-done]')).toBeNull()
    expect(two!.textContent).toBe(last!.textContent)
    on.sent = {}
    await draw(three())
    expect(rows('gate')[1]!.innerHTML).toBe(before)
  })

  it('the list shown again is opened again, whatever was open meanwhile', async () => {
    const n = three()
    await draw({ ...n, gates: n.gates.slice(0, 2) })
    on.listed = false
    await draw({ ...n, gates: n.gates.slice(1) })
    on.listed = true
    await draw({ ...n, gates: n.gates.slice(1) })
    expect(rows('gate').map(r => r.getAttribute('data-id'))).toEqual(['g2', 'g3'])
    expect(host.querySelector('[data-fresh]')).toBeNull()
  })
})

describe('a machine cut off with work waiting for it', () => {
  const cut = { machine: 'far', name: 'desk\u202emini', since_ms: Date.parse('2026-12-10T13:58:00Z'), agents: 2 }
  const none = { ...waits(), gates: [], approvals: [], messages: [], stopped: [], leads: [], managers: [], findings: [], sign_in: [], quota: [], cut_off: [cut] }

  it('is one row: its name, since when, how many wait; no control; its head opens its card', async () => {
    await draw(none)
    expect(group('machines')!.querySelector('h3')!.textContent).toBe('Machines 1')
    const [r] = rows('cut_off')
    expect(r!.textContent).toContain('desk⟨U+202E⟩mini: cut off since')
    expect(r!.textContent).toContain('2 agents, including pending starts')
    expect(r!.querySelectorAll('button')).toHaveLength(1)
    await act(async () => head(r!).click())
    expect(moved).toEqual([{ kind: 'machines', machine: 'far', right: 'needs' }])
    await draw({ ...none, cut_off: [{ ...cut, agents: 1 }] })
    expect(rows('cut_off')[0]!.textContent).toContain('1 agent, including pending starts')
  })

  it('that falls due while the list is open waits behind "1 new"; back, it stays, settled, until the list is opened again', async () => {
    await draw({ ...none, cut_off: [] })
    await draw(none)
    expect(rows('cut_off')).toHaveLength(0)
    const fresh = host.querySelector<HTMLButtonElement>('[data-fresh]')!
    expect(fresh.textContent).toBe('1 new')
    await act(async () => fresh.click())
    expect(rows('cut_off')).toHaveLength(1)
    await draw({ ...none, cut_off: [] })
    expect(rows('cut_off')[0]!.textContent).toContain('no longer waits')
    expect(group('machines')!.querySelector('h3')!.textContent).toBe('Machines 0')
    await act(async () => root.render(<></>))
    await draw({ ...none, cut_off: [] })
    expect(rows('cut_off')).toHaveLength(0)
  })
})

describe('while open, the list changes only by the reader\'s act: what arrives waits behind "N new" (P2-3)', () => {
  const fresh = () => host.querySelector<HTMLButtonElement>('[data-fresh]')
  const order = () => [...host.querySelectorAll('[data-row]')].map(r => r.getAttribute('data-id'))

  it('two messages on screen, the first gate arrives: no group comes above them; one line says it; a click puts it in', async () => {
    const n = waits()
    const two = { ...n, gates: [], sign_in: [], messages: n.messages.slice(0, 2) }
    await draw(two)
    const before = order()
    expect(fresh()).toBeNull()
    await draw({ ...two, gates: n.gates })
    expect(order()).toEqual(before)
    expect(group('blocking')).toBeNull()
    expect(fresh()!.textContent).toBe('1 new')
    await act(async () => fresh()!.click())
    expect(fresh()).toBeNull()
    expect(rows('gate').map(r => r.getAttribute('data-id'))).toEqual(n.gates.map(g => g.task))
    expect(order()).toEqual([...n.gates.map(g => g.task), ...before])
  })

  it('a request and a message that arrive are counted together; opening the list again puts them in too', async () => {
    const n = waits()
    const one = { ...n, messages: n.messages.slice(0, 1) }
    await draw(one)
    const a = asks().approvals
    await draw({ ...one, approvals: a, messages: n.messages.slice(0, 2) })
    expect(fresh()!.textContent).toBe('2 new')
    expect(rows('approval')).toHaveLength(0)
    expect(rows('message')).toHaveLength(1)
    await act(async () => root.render(<></>))
    await draw({ ...one, approvals: a, messages: n.messages.slice(0, 2) })
    expect(fresh()).toBeNull()
    expect([rows('approval').length, rows('message').length]).toEqual([1, 2])
  })

  it('nothing waited when it was opened: the line alone, not "nothing needs you"', async () => {
    const none = { gates: [], approvals: [], questions: [], rules: [], messages: [], stopped: [], leads: [], managers: [], findings: [], sign_in: [], quota: [], cut_off: [], project_titles: {}, names: {} }
    await draw(none)
    await draw({ ...none, gates: waits().gates })
    expect(fresh()!.textContent).toBe('1 new')
    expect(host.textContent).not.toContain('Nothing needs you.')
  })
})

describe('the one read (21.2 rule 4)', () => {
  it('reads the needs and then every unread page to the end', async () => {
    svc.needs = { ...f.waits.first, questions: [question], rules: [change], quota: [], cut_off: [], stopped: [], leads: [], managers: [], findings: [] }
    svc.pages = [...f.waits.pages]
    let got: LiveRead<AllNeeds> | undefined
    function Reader() {
      got = useNeedsRead()
      return null
    }
    await act(async () => root.render(frame(<Reader />)))
    await vi.waitFor(() => expect(got?.data).toBeDefined())
    expect(got!.data).toEqual({ ...waits(), questions: [question], rules: [change] })
    const afters = svc.calls.filter(c => c[0] === 'unreadAll').map(c => c[1])
    expect(afters).toEqual([f.waits.first.messages.next, ...f.waits.pages.slice(0, -1).map(p => p.next)])
    // Its author's only message is read: the row that stays (lib/kept.ts) is drawn with the same names.
    const { names } = got!.data!
    svc.needs = { ...f.waits.first, messages: { items: [] } }
    await act(async () => got!.retry())
    await vi.waitFor(() => expect(got!.data!.messages).toEqual([]))
    expect(got!.data!.names).toEqual(names)
  })
})

describe('in a hidden tab (14.3, its one exception)', () => {
  for (const wanted of [true, false])
    it(`reads ${wanted ? 'while the sound or the notification is on' : 'nothing with both off'}`, async () => {
      told.wanted = wanted
      svc.needs = f.asks.needs
      function Reader() {
        useNeedsRead()
        return null
      }
      await act(async () =>
        root.render(
          <LiveContext.Provider value={new Live({ hidden: () => true }, () => 0)}>
            <Reader />
          </LiveContext.Provider>,
        ),
      )
      await act(async () => {})
      expect(svc.calls.filter(c => c[0] === 'needs')).toHaveLength(wanted ? 1 : 0)
    })
})

/** What an agent asks and does not wait for (8.4), and a change of the rules a manager suggests. */
const question: Answer['questions'][number] = { message: 'q1', agent: 'a7', agent_name: 'fire\u202efox', role: 'worker', task: { id: 't7', name: 'i14#2' }, intent: { id: 'i14', title: 'Quotas \u202eused up' }, project: 'p', title: 'Which colour\u202e of the two?', more: 1, since: '2026-12-26T10:00:00Z' }
const change: Answer['rules'][number] = { id: 'v1', project: 'p', audience: 'leads', message: 'm9', since: '2026-12-26T11:00:00Z' }

describe('a question that waits and a suggested change of the rules are one row each, among what blocks', () => {
  const only = (o: Partial<AllNeeds>): AllNeeds => ({ ...waits(), project_titles: { p: 'Har\u202ebor' }, gates: [], messages: [], sign_in: [], ...o })

  it('a question: who asks, a worker with its role; what it asks, and how many more; its project and intent; it opens its page, and holds no answer', async () => {
    await draw(only({ questions: [question, { ...question, message: 'q2', agent_name: 'manager', role: 'manager', task: null, intent: null, more: 0 }] }))
    expect(group('blocking')!.querySelector('h3')!.textContent).toBe('Blocking 2')
    const [worker, manager] = rows('question')
    expect([worker, manager].map(r => r!.querySelector('.title')!.textContent)).toEqual(['fire⟨U+202E⟩fox worker asks', 'manager asks'])
    expect([worker, manager].map(r => r!.querySelector('.meta')!.textContent)).toEqual(['Har⟨U+202E⟩bor / Quotas ⟨U+202E⟩used up', 'Har⟨U+202E⟩bor'])
    expect([worker, manager].map(r => r!.querySelector('.top')!.textContent)).toEqual(['Which colour⟨U+202E⟩ of the two?+1', 'Which colour⟨U+202E⟩ of the two?'])
    expect(worker!.querySelector('.top')!.getAttribute('title')).toBe('Which colour⟨U+202E⟩ of the two?')
    expect(worker!.querySelectorAll('button, textarea, input')).toHaveLength(1)
    await act(async () => head(worker!).click())
    expect(moved).toEqual([{ page: { project: 'p', intent: 'i14', card: 'q1' }, right: 'needs' }])
    // Answered or settled while the list is open: it no longer waits, and is not counted.
    await draw(only({}))
    expect(rows('question').map(r => r.textContent!.includes('no longer waits'))).toEqual([true, true])
    expect(group('blocking')!.querySelector('h3')!.textContent).toBe('Blocking 0')
  })

  it('a change of the rules: of which text, its project; it opens its page', async () => {
    await draw(only({ rules: [change, { ...change, message: 'm8', audience: 'everyone' }, { ...change, message: 'm7', audience: 'manager' }] }))
    expect(rows('rules').map(r => r.querySelector('.title')!.textContent)).toEqual(['Change the rules for running the work', 'Change the rules for everyone', 'Change the rules for the manager'])
    expect(rows('rules')[0]!.querySelector('.meta')!.textContent).toBe('Har⟨U+202E⟩bor')
    expect(rows('rules')[0]!.querySelectorAll('button')).toHaveLength(1)
    await act(async () => head(rows('rules')[0]!).click())
    expect(moved).toEqual([{ page: { project: 'p', card: 'm9' }, right: 'needs' }])
  })
})

describe('a new row sounds and notifies (7.2, 18)', () => {
  function News({ n }: { n: AllNeeds }) {
    useNeedsNews({ data: n, error: undefined, retry: () => {} }, () => void moved.push('the conversation'), () => void moved.push('the work'))
    return null
  }
  const tell = (n: AllNeeds) => act(async () => root.render(frame(<News n={n} />)))
  // The user is in another window, but where a test says otherwise.
  let front: boolean
  beforeEach(() => {
    front = false
    vi.spyOn(document, 'hasFocus').mockImplementation(() => front)
  })
  afterEach(() => vi.mocked(document.hasFocus).mockRestore())

  it('a row that comes while the window is in front sounds and does not notify, nor later, when the user has left', async () => {
    const before = waits(), a = asks().approvals[0]!
    front = true
    await tell(before)
    await tell({ ...before, approvals: [a] })
    expect([told.played, told.notified]).toEqual([[[`approval:${a.approval.id}`]], []])
    front = false
    await tell({ ...before, approvals: [{ ...a }] })
    expect(told.notified).toEqual([])
    // What comes then does.
    await tell({ ...before, approvals: [a], questions: [question] })
    expect(told.notified.map(x => x[2])).toEqual(['message:q1'])
  })

  it("a notification is not closed by the window coming to the front, only by its row leaving", async () => {
    const before = waits()
    await tell(before)
    const more = { ...before, questions: [question] }
    await tell(more)
    expect(told.notified).toHaveLength(1)
    front = true
    await tell({ ...more })
    expect(told.closed).toEqual([])
    await tell(before)
    expect(told.closed).toEqual(['message:q1'])
  })

  it('what was there at load is not news; a row that comes is, once; one that only changes is not', async () => {
    const before = waits()
    await tell(before)
    expect([told.played, told.notified]).toEqual([[], []])
    const after = asks()
    const more: AllNeeds = { ...before, approvals: after.approvals }
    await tell(more)
    const a = after.approvals[0]!
    expect(told.played).toEqual([[`approval:${a.approval.id}`]])
    expect(told.notified.map(x => x.slice(0, 3))).toEqual([[`${a.agent_name} asks you`, a.approval.summary, `approval:${a.approval.id}`]])
    await tell({ ...more, approvals: [{ ...a, approval: { ...a.approval, summary: `${a.approval.summary} (changed)` } }] })
    expect([told.played.length, told.notified.length]).toEqual([1, 1])
  })

  it('a question and a change of the rules are news once each, and not when they are settled; each opens its page', async () => {
    const n = { ...waits(), project_titles: { p: 'Har\u202ebor' } }
    await tell(n)
    await tell({ ...n, questions: [question] })
    await tell({ ...n, questions: [question], rules: [change] })
    await tell({ ...n, questions: [{ ...question }], rules: [change] })
    expect(told.played).toEqual([['message:q1'], ['message:m9']])
    expect(told.notified.map(x => x.slice(0, 3))).toEqual([['fire⟨U+202E⟩fox worker asks', 'Which colour⟨U+202E⟩ of the two?', 'message:q1'], ['Change the rules for running the work', 'Har⟨U+202E⟩bor', 'message:m9']])
    for (const [, , , o] of told.notified) await act(async () => (o as { open: () => void }).open())
    expect(svc.calls.filter(c => c[0] === 'message').map(c => c[1])).toEqual(['q1', 'm9'])
    const page = expect.objectContaining({ card: f.asks.card.message.id })
    expect(moved).toEqual([{ page, outside: true }, 'the work', { page, outside: true }, 'the work'])
    await tell(n)
    expect([told.played.length, told.notified.length, told.closed]).toEqual([2, 2, ['message:q1', 'message:m9']])
  })

  it('a command’s summary is drawn strictly: a space that is not the plain one is marked', async () => {
    const a = asks().approvals[0]!
    const row = { ...a, approval: { ...a.approval, kind: 'command' as const, summary: 'rm\u00a0-rf ~/x' } }
    await tell(waits())
    await tell({ ...waits(), approvals: [row] })
    expect(told.notified.map(x => x[1])).toEqual(['rm⟨U+00A0⟩-rf ~/x'])
    await draw({ ...asks(), approvals: [row] }, f.asks.projects)
    const top = rows('approval')[0]!.querySelector('.top')!
    expect([top.textContent, top.getAttribute('title')]).toEqual(['rm⟨U+00A0⟩-rf ~/x', 'rm⟨U+00A0⟩-rf ~/x'])
  })

  it('a machine that falls due is news once; one cut off again is news again; it opens its card', async () => {
    const before = waits()
    const cut = { machine: 'far', name: 'studio', since_ms: 1, agents: 1 }
    await tell(before)
    await tell({ ...before, cut_off: [cut] })
    await tell({ ...before, cut_off: [{ ...cut, agents: 2 }] })
    await tell(before)
    await tell({ ...before, cut_off: [{ ...cut, since_ms: 2 }] })
    expect(told.notified.map(x => x.slice(0, 3))).toEqual(Array(2).fill(['A machine is cut off', 'studio', 'cut_off:far']))
    ;(told.notified[0]![3] as { open: () => void }).open()
    expect(moved).toEqual([{ kind: 'machines', machine: 'far' }])
  })

  it("a request's notification and a message's bring their page into view", async () => {
    const all = waits(), m = all.messages.at(-1)!
    const before = { ...all, messages: all.messages.slice(0, -1) }
    await tell(before)
    await tell({ ...before, messages: [...before.messages, m] })
    await tell({ ...before, messages: [...before.messages, m], approvals: [asks().approvals[0]!] })
    const [message, request] = told.notified.map(x => x[3] as { open: () => void })
    message!.open()
    expect(moved.splice(0)).toEqual([{ page: expect.objectContaining({ card: m.id }), outside: true }, 'the work'])
    request!.open()
    await vi.waitFor(() => expect(moved).toEqual([{ page: expect.objectContaining({ card: f.asks.card.message.id }), outside: true }, 'the work']))
  })

  it('a notification does not stay until clicked; it is closed when its row leaves (P2-5)', async () => {
    const before = waits()
    await tell(before)
    const a = asks().approvals[0]!
    await tell({ ...before, approvals: [a] })
    expect(told.notified).toHaveLength(1)
    const [, , key, o] = told.notified[0]! as [string, string, string, { open: () => void; stay: boolean }]
    expect(o.stay).toBe(false)
    expect(told.closed).toEqual([])
    // The request is answered (on its card): its row leaves, its notification goes.
    await tell(before)
    expect(told.closed).toEqual([key])
  })

  it("a click on a request's notification whose card cannot be read opens needs you, where its row is", async () => {
    const before = waits()
    await tell(before)
    const a = asks().approvals[0]!
    await tell({ ...before, approvals: [a] })
    const [, , , o] = told.notified[0]! as [string, string, string, { open: () => void }]
    svc.messageFails = true
    o.open()
    await vi.waitFor(() => expect(moved).toEqual([{ kind: 'home', right: 'needs' }, 'the conversation']))
  })

  it.each([['opens', false], ['cannot be read', true]])("a click on a request's notification whose card %s only after the user moved on changes nothing", async (_, fails) => {
    const before = waits()
    await tell(before)
    await tell({ ...before, approvals: [asks().approvals[0]!] })
    const [, , , o] = told.notified[0]! as [string, string, string, { open: () => void }]
    svc.messageFails = fails
    const letGo = holdMessages()
    o.open()
    move()
    await letGo()
    expect(moved).toEqual([])
  })

  it('switched off: no sound, no notification, and the rows seen meanwhile are not news later', async () => {
    told.wanted = false
    await tell(waits())
    const a = asks().approvals[0]!
    await tell({ ...waits(), approvals: [a] })
    told.wanted = true
    await tell({ ...waits(), approvals: [a] })
    expect([told.played, told.notified]).toEqual([[], []])
  })
})
