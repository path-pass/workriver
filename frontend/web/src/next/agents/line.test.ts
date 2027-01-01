// An agent's line against page.md 5.3's first table, row by row, and what stands beside and
// under it: the service decides the row, the page says it.
import { describe, expect, it } from 'vitest'
import i18n from 'i18next'
import '@/i18n'
import '@/i18n/next'
import en from '@/i18n/next/agents/en'
import ja from '@/i18n/next/agents/ja'
import zhCN from '@/i18n/next/agents/zh-CN'
import type { Agent, Machine, Order, Situation } from '../api/wire'
import { held, cutOff, idle, line, listed, orderWords, outcome, roleKey, shortTime, unreached, unusable, waitingCount, written, type Words } from './line'

const agent = (situation: Situation, more: Partial<Agent> = {}): Agent => ({
  id: 'a1', machine: 'm', project: 'p', intent: 'i', role: 'worker', name: 'worker-3', harness: 'codex', model: null, generation: 2, turn: 7,
  start_again: false, state: 'idle', state_since_ms: 1000, unusable_reason: null, unusable_since_ms: null, started_by: { kind: 'user' }, start_error: null,
  runs_model: null, runs_version: null, closed_generation: null, blind: null, situation, ...more,
})
const working = agent({ row: 'working' })
const nameOf = (id: string) => (id === 'lead' ? 'teamlead-1' : id)
const order = (kind: Order['kind'], word: Order['word'], more: Partial<Order> = {}): Order => ({ id: `${kind}-1`, kind, generation: 2, turn: 7, state: 'waiting', reason: null, word, ...more })

describe("5.3's table: the row the service decided, in words, colour and the user's actions", () => {
  it('rows 1 to 3: a close that cannot complete, orange, "end processes"', () => {
    for (const [row, key] of [['close_unanswered', 'row.closeUnanswered'], ['close_harness_runs', 'row.closeHarnessRuns'], ['close_not_up', 'row.closeNotUp']] as const) {
      const l = line(agent({ row }), nameOf)
      expect([l.says?.key, l.tone, l.acts]).toEqual([key, 'hold', ['endProcesses']])
    }
  })
  it('row 4: closing…, with the close as the user ordered it; while starting, "as soon as it has started"; no action', () => {
    const close = order('close', 'not_delivered')
    const l = line(agent({ row: 'closing' }, { orders: [order('stop', 'took_effect'), close] }), nameOf)
    expect([l.says?.key, l.tone, l.acts, l.closing]).toEqual(['row.closing', 'amber', [], close])
    expect(line(agent({ row: 'closing' }, { state: 'starting' }), nameOf).says?.key).toBe('row.closingWhenStarted')
    expect(line(agent({ row: 'closing' }), nameOf).closing, "a teamlead's close is not the user's: none to show").toBeNull()
  })
  it('row 5: closed with processes still running, orange, "end processes"', () => {
    const situation = { row: 'closed_running', running: 2 } as const
    const l = line(agent(situation), nameOf)
    expect([l.says, l.tone, l.acts]).toEqual([{ key: 'row.closedRunning', values: { count: 2 } }, 'hold', ['endProcesses']])
    const manager = (start_again: boolean) => agent(situation, { role: 'manager', intent: null, state: 'closed', start_again })
    expect(line(manager(false), nameOf).acts).toEqual(['endProcesses'])
    expect(line(manager(true), nameOf).acts).toEqual(['startAgain', 'endProcesses'])
  })
  it("the manager's line, closed or stopped (rows 6 and 11), carries its start again (W6), whatever team", () => {
    const manager = { start_again: true, role: 'manager' as const, intent: null }
    expect(line(agent({ row: 'closed', by: { kind: 'user' } }, manager), nameOf).acts).toEqual(['startAgain'])
    expect(line(agent({ row: 'closed', by: null }, { ...manager, generation: 0 }), nameOf).acts).toEqual(['startAgain'])
    expect(line(agent({ row: 'stopped' }, { ...manager, state: 'stopped', start_error: { kind: 'too_late' } }), nameOf).acts).toEqual(['startAgain', 'close'])
    expect(line(agent({ row: 'idle' }, manager), nameOf).acts).toEqual(['close'])
  })
  it('row 6: closed by you, by its teamlead, by workriver; start number 0 says no state', () => {
    expect(line(agent({ row: 'closed', by: { kind: 'user' } }), nameOf).says?.key).toBe('row.closedByYou')
    expect(line(agent({ row: 'closed', by: { kind: 'agent', agent: 'lead' } }), nameOf).says?.key).toBe('row.closedByLead')
    expect(line(agent({ row: 'closed', by: { kind: 'workriver' } }), nameOf).says?.key).toBe('row.closedByWorkriver')
    const lead = line(agent({ row: 'closed', by: { kind: 'agent', agent: 'lead' } }, { role: 'teamlead' }), nameOf)
    expect(lead.says).toEqual({ key: 'row.closedBy', values: { who: 'teamlead-1' } })
    const never = line(agent({ row: 'closed', by: null }, { generation: 0, role: 'teamlead' }), nameOf)
    expect([never.says, never.tone]).toEqual([null, 'neutral'])
  })
  it('row 6: only a restart offered by the service is drawn', () => {
    const closed = (start_again: boolean) => agent({ row: 'closed', by: { kind: 'user' } }, { role: 'teamlead', start_again })
    expect(line(closed(false), nameOf).acts).toEqual([])
    expect(line(closed(true), nameOf).acts).toEqual(['startAgain'])
    const worker = line(agent({ row: 'closed', by: null }), nameOf)
    expect([worker.acts, worker.note]).toEqual([[], { key: 'note.staysClosed' }])
  })
  it("row 6: closed by its machine's removal; the way out stands where start again would", () => {
    const gone = (more: Partial<Agent>) => line(agent({ row: 'machine_removed' }, { state: 'closed', ...more }), nameOf)
    const worker = gone({})
    expect([worker.says, worker.tone, worker.acts, worker.note]).toEqual([{ key: 'row.machineRemoved' }, 'neutral', [], { key: 'note.staysClosed' }])
    for (const role of ['manager', 'teamlead'] as const)
      expect(gone({ role, removed_machine: 'far' }).note).toEqual({ key: `note.${role}Removed`, values: { machine: 'far' } })
    // One the user had closed before says so still, with the same way out.
    const before = line(agent({ row: 'closed', by: { kind: 'user' } }, { role: 'teamlead', removed_machine: 'far' }), nameOf)
    expect([before.says?.key, before.note?.key, before.acts]).toEqual(['row.closedByYou', 'note.teamleadRemoved', []])
  })
  it('under any row, since when its machine is cut off (orange); nothing while it is not', () => {
    expect(cutOff(agent({ row: 'idle' }))).toBeNull()
    for (const row of ['lost', 'starting', 'stopped', 'idle'] as const)
      expect(cutOff(agent({ row }, { cut_off_ms: 7 }))).toEqual({ key: 'beside.cutOff', values: { since: 7 }, tone: 'hold' })
  })
  it('beside a start that stopped on another machine, the cut names its own', () => {
    const moved = agent({ row: 'stopped' }, { role: 'manager', machine: 'new', stopped_on: 'desk', state: 'stopped', start_error: { kind: 'process_gone' }, cut_off_ms: 7 })
    const machines = [{ id: 'new', name: 'mini' }] as Machine[]
    expect(cutOff(moved, machines)).toEqual({ key: 'beside.cutOffNamed', values: { machine: 'mini', since: 7 }, tone: 'hold' })
    expect(cutOff({ ...moved, stopped_on: undefined }, machines)).toEqual({ key: 'beside.cutOff', values: { since: 7 }, tone: 'hold' })
    expect([en, zhCN, ja].map(l => l.beside.cutOffNamed)).toEqual(['{{machine}} cut off since {{since}}', '{{machine}} 从 {{since}} 起断线', '{{machine}} が {{since}} から切断中'])
  })
  it('rows 7 to 10: starting (amber), the sidecar silent or gone (orange), lost since when (orange); close', () => {
    expect([line(agent({ row: 'starting' }), nameOf).says?.key, line(agent({ row: 'starting' }), nameOf).tone]).toEqual(['row.starting', 'amber'])
    expect(line(agent({ row: 'unanswered' }), nameOf).says?.key).toBe('row.unanswered')
    expect(line(agent({ row: 'harness_runs' }), nameOf).says?.key).toBe('row.harnessRuns')
    expect(line(agent({ row: 'lost' }, { state_since_ms: 5 }), nameOf).says).toEqual({ key: 'row.lost', values: { since: 5 } })
    for (const row of ['starting', 'unanswered', 'harness_runs', 'lost'] as const) expect(line(agent({ row }), nameOf).acts).toEqual(['close'])
    for (const row of ['unanswered', 'harness_runs', 'lost'] as const) expect(line(agent({ row }), nameOf).tone).toBe('hold')
  })
  it('a failed start is shown on its original machine after a move', () => {
    const moved = agent({ row: 'stopped' }, {
      role: 'manager', machine: 'new', stopped_on: 'desk', state: 'stopped', harness: 'codex',
      harness_error: 'not_added', start_again: true,
    })
    expect(line(moved, nameOf).says).toEqual({ key: 'row.not_added', values: { agent: moved.name, machine: 'desk', harness: 'codex' } })
    expect(line(moved, nameOf).acts).toEqual(['startAgain', 'close'])
  })

  it('row 11: stopped with why; a teamlead starts again (as row 6) and closes; a worker closes and its teamlead can resume it', () => {
    const lead = line(agent({ row: 'stopped' }, { role: 'teamlead', start_again: true, start_error: { kind: 'process_gone' } }), nameOf)
    expect([lead.says, lead.tone, lead.acts, lead.note]).toEqual([{ key: 'row.stoppedWhy', values: { why: { kind: 'process_gone' } } }, 'neutral', ['startAgain', 'close'], null])
    expect(line(agent({ row: 'stopped' }, { role: 'teamlead' }), nameOf).acts).toEqual(['close'])
    const worker = line(agent({ row: 'stopped' }), nameOf)
    expect([worker.says?.key, worker.acts, worker.note]).toEqual(['row.stopped', ['close'], { key: 'note.leadCanResume' }])
  })
  it('rows 13 to 15: waiting for you (violet), working with its turn (amber), idle since (neutral); stop the turn the line shows', () => {
    const blocked = line(agent({ row: 'blocked' }), nameOf)
    expect([blocked.says?.key, blocked.tone, blocked.acts]).toEqual(['row.blocked', 'you', ['stop', 'close']])
    const working = line(agent({ row: 'working' }), nameOf)
    expect([working.says, working.tone, working.acts]).toEqual([{ key: 'row.workingTurn', values: { turn: 7 } }, 'amber', ['stop', 'close']])
    const idle = line(agent({ row: 'idle' }, { state_since_ms: 9 }), nameOf)
    expect([idle.says, idle.tone, idle.acts]).toEqual([{ key: 'row.idle', values: { since: 9 } }, 'neutral', ['close']])
    // The service always names a turn: the first is 0, said and stopped as any other.
    const first = line(agent({ row: 'working' }, { turn: 0 }), nameOf)
    expect([first.says, first.acts]).toEqual([{ key: 'row.workingTurn', values: { turn: 0 } }, ['stop', 'close']])
    expect(line(agent({ row: 'blocked' }, { turn: 0 }), nameOf).acts).toEqual(['stop', 'close'])
  })
  it('a row the service does not send is its fault: thrown, for the row to fall to its boundary', () => {
    expect(() => line(agent({ row: 'dancing' } as unknown as Situation), nameOf)).toThrow(/dancing/)
  })
})

describe('beside and under the line', () => {
  it('rows 12 and 12a: the state as last stated, the harness that cannot be used beside it', () => {
    const quota = agent({ row: 'idle' }, { unusable_reason: 'quota', unusable_since_ms: 500 })
    expect(line(quota, nameOf).says?.key, 'the state word stays').toBe('row.idle')
    expect(unusable(quota)).toEqual({ key: 'beside.quota', values: { since: 500 }, tone: 'neutral' })
    const signIn = agent({ row: 'working' }, { unusable_reason: 'sign_in', unusable_since_ms: 500 })
    expect([line(signIn, nameOf).says?.key, line(signIn, nameOf).acts]).toEqual(['row.workingTurn', ['stop', 'close']])
    expect(unusable(signIn)).toEqual({ key: 'beside.signIn', values: { since: 500 }, tone: 'you' })
    expect(unusable(agent({ row: 'idle' }))).toBeNull()
  })
  it('an unusable reason the page has no words for is said as the harness stated it, never as a sign-in', () => {
    const other = agent({ row: 'idle' }, { unusable_reason: 'region_blocked', unusable_since_ms: 500 })
    expect(unusable(other)).toEqual({ key: 'beside.other', values: { since: 500, reason: 'region_blocked' }, tone: 'hold' })
  })
  it('what waits: the message it is held at since it was begun, how many behind it; or how many wait', () => {
    const at = '2026-12-10T08:00:00Z'
    const a = agent({ row: 'working' }, { waits: { held: { message: 'm1', since: at }, waiting: 3 } })
    expect(held(a)).toEqual({ message: 'm1', since: Date.parse(at), behind: 3 })
    expect(held(agent({ row: 'idle' }, { waits: { held: null, waiting: 2 } }))).toBeNull()
    expect(waitingCount(agent({ row: 'idle' }, { waits: { held: null, waiting: 2 } }))).toBe(2)
    expect(waitingCount(agent({ row: 'idle' })), 'not the reader’s part: nothing').toBe(0)
  })
  it("an order's words: by its kind where it took effect, its reason where it ended with one", () => {
    expect(orderWords(working, order('stop', 'took_effect'))).toEqual({ reason: null, word: 'order.stopped.took_effect' })
    expect(orderWords(working, order('close', 'took_effect'))).toEqual({ reason: null, word: 'order.closed.took_effect' })
    expect(orderWords(working, order('stop', 'not_delivered_ended', { reason: 'turn_ended' }))).toEqual({ reason: 'order.reason.turn_ended', word: 'order.word.not_delivered_ended' })
    expect(orderWords(working, order('close', 'in_progress'))).toEqual({ reason: null, word: 'order.word.in_progress' })
  })
  it.each([
    ['stop', 'took_effect', 'order.stopped.took_effect'],
    ['stop', 'not_delivered_ended', 'order.word.not_delivered_ended'],
    ['stop', 'did_not_take_effect', 'order.word.did_not_take_effect'],
    ['stop', 'cannot_be_confirmed', 'order.word.cannot_be_confirmed'],
    ['close', 'not_delivered', 'order.word.not_delivered'],
    ['close', 'in_progress', 'order.word.in_progress'],
  ] as const)('a %s that is %s, its agent at work, reads %s', (kind, word, key) => {
    expect(orderWords(working, order(kind, word))).toEqual({ reason: null, word: key })
  })
  // A stop with no result yet, by what its agent is now: delivery.md 8 lets its record stay so for good.
  it.each<[string, Agent, boolean]>([
    ['at work', working, true],
    ['blocked', agent({ row: 'blocked' }), true],
    ['idle: its turn has just ended', agent({ row: 'idle' }), true],
    ['closing', agent({ row: 'closing' }), true],
    ['stopped before the stop reached it', agent({ row: 'stopped' }, { state: 'stopped' }), false],
    ['closed', agent({ row: 'closed', by: { kind: 'user' } }, { state: 'closed' }), false],
    ['closed, its processes still running', agent({ row: 'closed_running', running: 1 }, { state: 'closed' }), false],
    ['on a machine that was removed', agent({ row: 'machine_removed' }, { state: 'closed' }), false],
    ['lost after the stop had begun', agent({ row: 'lost' }, { state: 'lost' }), false],
    ['gone, its harness still running', agent({ row: 'harness_runs' }, { state: 'lost' }), false],
    ['not answering', agent({ row: 'unanswered' }), false],
    ['with a close not answered', agent({ row: 'close_unanswered' }), false],
    ['at work on a machine cut off', agent({ row: 'working' }, { cut_off_ms: 1 }), false],
    ['started again since', agent({ row: 'working' }, { generation: 3 }), false],
  ])('a stop with no result, its agent %s: stopping…, or what its record says', (_, a, stopping) => {
    for (const word of ['not_delivered', 'in_progress'] as const)
      expect(orderWords(a, order('stop', word)), word).toEqual({ reason: null, word: stopping ? 'order.stopping' : `order.word.${word}` })
  })
  it('the role, a blind worker apart; the teamlead first, then the workers by name', () => {
    expect(roleKey(agent({ row: 'idle' }))).toBe('role.worker')
    expect(roleKey(agent({ row: 'idle' }, { blind: 't9' }))).toBe('role.blind')
    const names = listed([agent({ row: 'idle' }, { id: 'b', name: 'worker-b' }), agent({ row: 'idle' }, { id: 'l', name: 'zz', role: 'teamlead' }), agent({ row: 'idle' }, { id: 'a', name: 'worker-a' })]).map(a => a.id)
    expect(names).toEqual(['l', 'a', 'b'])
  })
})

describe("how the user's last act ended (page.md 5.3)", () => {
  const none = new Set<string>()
  const of = (...orders: Order[]) => agent({ row: 'working' }, { orders })
  it('"not done" when the stop or close ended without effect; the turn that had ended by itself is no failure', () => {
    const refused = order('stop', 'did_not_take_effect', { reason: 'refused' })
    const over = order('stop', 'not_delivered_ended', { reason: 'turn_ended' })
    expect(outcome(of(refused), none)).toEqual({ kind: 'not_done', order: refused })
    expect(outcome(of(over), none)).toEqual({ kind: 'turn_ended', order: over })
    for (const word of ['not_delivered', 'in_progress', 'took_effect', 'cannot_be_confirmed'] as const) expect(outcome(of(order('stop', word)), none)).toBeNull()
  })
  it('is of the last act alone: another after it, or a new one of the page, takes it away', () => {
    const refused = order('stop', 'did_not_take_effect', { reason: 'refused' })
    expect(outcome(of(refused, order('close', 'in_progress')), none)).toBeNull()
    expect(outcome(of(refused), new Set([refused.id]))).toBeNull()
  })
  it('an order waits for an agent that cannot be reached only while it cannot', () => {
    const waits = order('stop', 'not_delivered')
    expect(unreached(agent({ row: 'lost' }), waits)).toBe(true)
    expect(unreached(agent({ row: 'idle' }, { cut_off_ms: 1 }), waits)).toBe(true)
    expect(unreached(agent({ row: 'working' }), waits)).toBe(false)
    expect(unreached(agent({ row: 'lost' }), order('stop', 'in_progress'))).toBe(false)
  })
})

describe('row 15, its harness running commands in the background', () => {
  const since = new Date().setHours(14, 2, 0, 0)
  const busy = (text: string, count = 1) => agent({ row: 'idle' }, { state_since_ms: since, background: { text, count } })
  const said = (w: Words, lang: string) => (i18n.getFixedT(lang) as unknown as (k: string, v?: object) => string)(`next.agents:${w.key}`, written(w.values, lang, () => ''))
  const words = (a: Agent, lang: string) => said(line(a, nameOf).says!, lang)
  const at = (lang: string) => shortTime(since, lang)

  it.each([
    ['en', `idle since ${at('en')} · background command running: “\u2068Wait five seconds\u2069”`, `idle since ${at('en')} · 3 background commands running, first: “\u2068Wait five seconds\u2069”`],
    ['zh-CN', `自 ${at('zh-CN')} 起空闲 · 后台命令运行中：“\u2068Wait five seconds\u2069”`, `自 ${at('zh-CN')} 起空闲 · 3 个后台命令运行中，第一个：“\u2068Wait five seconds\u2069”`],
    ['ja', `${at('ja')} から待機中 · バックグラウンドコマンド実行中：「\u2068Wait five seconds\u2069」`, `${at('ja')} から待機中 · 3 件のバックグラウンドコマンド実行中、最初：「\u2068Wait five seconds\u2069」`],
  ])('one by its text; several by their number, then the first (%s)', (lang, one, several) => {
    expect(words(busy('Wait five seconds'), lang)).toBe(one)
    expect(words(busy('Wait five seconds', 3), lang)).toBe(several)
    expect(line(busy('Wait five seconds', 3), nameOf)).toMatchObject({ tone: 'neutral', acts: ['close'] })
  })

  it.each([
    ['en', `idle since ${at('en')} · background command running`, `idle since ${at('en')} · 3 background commands running`, `idle since ${at('en')}`],
    ['zh-CN', `自 ${at('zh-CN')} 起空闲 · 后台命令运行中`, `自 ${at('zh-CN')} 起空闲 · 3 个后台命令运行中`, `自 ${at('zh-CN')} 起空闲`],
    ['ja', `${at('ja')} から待機中 · バックグラウンドコマンド実行中`, `${at('ja')} から待機中 · 3 件のバックグラウンドコマンド実行中`, `${at('ja')} から待機中`],
  ])('said without the command, and with none (%s)', (lang, one, several, none) => {
    expect(said(idle(busy('x'), false), lang)).toBe(one)
    expect(said(idle(busy('x', 3), false), lang)).toBe(several)
    expect(words(agent({ row: 'idle' }, { state_since_ms: since }), lang)).toBe(none)
  })

  it('the command is text: markup, a template, the separator and the closing mark stay as they are; what reorders or hides is shown', () => {
    const plain = '<b>a</b> {{since}} $t(next.agents:row.blocked) $& · 3 “b” \u05d0\u05d1'
    for (const count of [1, 3]) expect(words(busy(plain, count), 'en')).toContain(`“\u2068${plain}\u2069”`)
    expect(words(busy('a\u2069\u202eb\u001bc \u00a9\u200d\u00ae'), 'en')).toContain('“\u2068a⟨U+2069⟩⟨U+202E⟩b␛c \u00a9⟨U+200D⟩\u00ae\u2069”')
  })
})

describe("the values of the line's words", () => {
  it('another’s text and a reason are made visible, each by itself; a number stays one, so that it chooses the plural', () => {
    expect(written({ who: 'a\u202eb', why: { kind: 'text', text: 'x' }, count: 1, turn: 7 }, 'en', () => 'exit \u202e1')).toEqual({ who: 'a⟨U+202E⟩b', why: 'exit ⟨U+202E⟩1', count: 1, turn: 7 })
  })
})
