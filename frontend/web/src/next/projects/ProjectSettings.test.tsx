import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { Refused } from '../api/client'
import { agent, editIntent, editProject, setLead, startTeamAgain } from '../api/calls'
import { Live } from '../api/live'
import { LiveContext } from '../api/useLive'
import type { Agent, Harness, Machine, Model, Project } from '../api/wire'
import { ProjectSettings } from './ProjectSettings'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

vi.mock('../api/calls', () => ({ intent: async () => ({ team: { lead: 'l' } }), agent: vi.fn(async () => null), project: async () => ({ repositories: [] }), machines: async () => ({ items: machines, this: 'here' }), editProject: vi.fn(), editIntent: vi.fn(), setLead: vi.fn(), startTeamAgain: vi.fn() }))

const harness = (name: string): Harness => ({
  harness: name, path: `/bin/${name}`, version: '1.0', models: null,
  seen_at_ms: 1, passed_version: null, check_result: null, check_summary: null, checked_at_ms: null, quota_seen_at_ms: null,
})
const connected = { connected: true, ever_connected: true, version: '1.2', heard_at_ms: null }
const removed = { connected: false, ever_connected: false, version: null, heard_at_ms: 1 }
const machines: Machine[] = [
  { id: 'away', name: 'server', state: 'active', ...connected, harnesses: [harness('remote')] },
  { id: 'gone', name: 'old', state: 'removed', ...removed, harnesses: [harness('retired')] },
  { id: 'here', name: 'desk', state: 'active', ...connected, harnesses: [harness('alpha'), harness('codex')] },
]

let root: ReturnType<typeof createRoot>
afterEach(() => { act(() => root.unmount()); vi.mocked(editIntent).mockClear() })

const placed = { machine: 'here', state: 'working' } as const
let project: Project
let row: Parameters<typeof ProjectSettings>[0]['manager']
const draw = (p: Project) => act(async () => root.render(
  <LiveContext.Provider value={new Live({ hidden: () => false }, () => 0)}>
    <ProjectSettings open project={p} machines={machines} manager={row} onOpenChange={() => {}} />
  </LiveContext.Provider>,
))
async function settings(manager: Model = { harness: 'codex', model: null }, at: typeof row = placed) {
  project = { id: 'p', title: 'First', state: 'open', manager, lead: { harness: 'alpha', model: null } }
  row = at
  root = createRoot(document.createElement('div'))
  await draw(project)
  return document.querySelector('[role="dialog"]')!
}

it.each([
  { role: 'manager', index: 0, names: ['alpha', 'codex', 'remote'] },
  { role: 'teamlead', index: 1, names: ['alpha', 'codex', 'remote'] },
])('W2 offers registered harnesses on eligible active machines for the $role', async ({ index, names }) => {
  const dialog = await settings()
  const trigger = dialog.querySelectorAll('[role="combobox"]')[index]
  act(() => { trigger.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true })) })
  expect([...document.querySelectorAll('[role="option"]')].map(o => o.textContent)).toEqual(names)
})

it('W2a tells the user why a working manager cannot move', async () => {
  const dialog = await settings()
  const change = [...dialog.querySelectorAll('button')].find(b => b.textContent === 'Change machine')
  expect(change?.disabled).toBe(true)
  expect(dialog.textContent).toContain('Close the manager or wait for it to stop before changing machines.')
})

it('W2a names the machine of the last start for what stays behind', async () => {
  const dialog = await settings(undefined, { machine: 'away', state: 'stopped', move_automatic: false, stopped_on: 'laptop' })
  act(() => [...dialog.querySelectorAll('button')].find(b => b.textContent === 'Change machine')!.click())
  const move = [...document.querySelectorAll('[role="dialog"]')].at(-1)!
  act(() => { move.querySelector('[role="combobox"]')!.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true })) })
  const desk = [...document.querySelectorAll('[role="option"]')].find(o => o.textContent === 'desk')!
  act(() => { desk.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })) })
  expect(move.textContent).toContain('processes left on laptop')
  expect(move.textContent).toContain('Work that hasn’t been pushed stays on laptop.')
})

it('W2 sends only what was changed since it opened or was last saved: not a model another window saved meanwhile', async () => {
  const manager = { harness: 'remote', model: 'saved' }
  const dialog = await settings(manager)
  expect(dialog.querySelector('[role="combobox"]')!.textContent).toBe('remote')
  const [title, managers] = [...dialog.querySelectorAll<HTMLInputElement>('section input')]
  const type = (field: HTMLInputElement, value: string) => act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(field, value)
    field.dispatchEvent(new Event('input', { bubbles: true }))
  })
  const save = () => act(async () => [...dialog.querySelectorAll('button')].find(b => b.textContent === 'Save')!.click())
  vi.mocked(editProject).mockClear()
  await save()
  expect(editProject).not.toHaveBeenCalled()
  // Another window saves a model: it is read, and not taken back.
  await draw({ ...project, manager: { harness: 'remote', model: 'theirs' } })
  type(title, 'Renamed')
  await save()
  expect(editProject).toHaveBeenLastCalledWith('p', { title: 'Renamed' })
  type(managers, 'mine')
  await save()
  expect(editProject).toHaveBeenLastCalledWith('p', { manager: { harness: 'remote', model: 'mine' } })
  // Back to what it opened with: a change of what was saved.
  type(title, 'First')
  await save()
  expect(editProject).toHaveBeenLastCalledWith('p', { title: 'First' })
  // A refused one is still to be saved.
  vi.mocked(editProject).mockRejectedValueOnce(new Error('made up'))
  type(title, 'Second')
  await save()
  await save()
  expect(editProject).toHaveBeenCalledTimes(5)
  expect(editProject).toHaveBeenLastCalledWith('p', { title: 'Second' })
})

it.each([
  { online: true, installed: true, names: ['server'] },
  { online: false, installed: true, names: [] },
  { online: true, installed: false, names: [] },
])('delegate_ready online=$online installed=$installed', async ({ online, installed, names }) => {
  const { IntentAct } = await import('./acts')
  const intent = {
    id: 'i', project: 'p', no: 1, title: 'Draft', goal: 'Goal', state: 'draft' as const, rank: 1, size: null,
    machine: null, brief: null, lead: { harness: 'remote', model: null }, supersedes: null, split_from: null, close_note: null, findings: 'teamlead' as const,
  }
  const choices = [
    { ...machines[0], connected: online, heard_at_ms: online ? null : 123, harnesses: installed ? machines[0].harnesses : [] },
    { ...machines[0], id: 'never', name: 'new', ...removed },
    machines[1], machines[2],
  ]
  root = createRoot(document.createElement('div'))
  await act(async () => root.render(
    <IntentAct act="delegate" intent={intent} machines={choices} onClose={() => {}} />,
  ))
  const trigger = document.querySelector('[role="combobox"]')!
  act(() => { trigger.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true })) })
  const options = [...document.querySelectorAll('[role="option"]')]
  expect(options.filter(o => !o.hasAttribute('data-disabled')).map(o => o.textContent)).toEqual(names)
  expect(options).toHaveLength(3)
  expect(options[1].textContent).toContain('not connected yet')
  expect(options[2].textContent).toContain('Add remote on desk')
  if (!online) expect(options[0].textContent).toContain('cut off since')
  else if (!installed) expect(options[0].textContent).toContain('Add remote on server')
})

it("an intent's edit dialog asks who decides its findings, and sends it", async () => {
  const { IntentAct } = await import('./acts')
  const intent = {
    id: 'i', project: 'p', no: 1, title: 'Draft', goal: 'Goal', state: 'draft' as const, rank: 1, size: null,
    machine: null, brief: null, lead: { harness: 'remote', model: null }, supersedes: null, split_from: null, close_note: null, findings: 'teamlead' as const,
  }
  root = createRoot(document.createElement('div'))
  await act(async () => root.render(<IntentAct act="edit" intent={intent} machines={[]} onClose={() => {}} />))
  const dialog = document.querySelector('[role="dialog"]')!
  expect(dialog.textContent).toContain('Who decides its findings')
  const save = () => act(async () => [...dialog.querySelectorAll('button')].find(b => b.textContent === 'Save')!.click())
  const trigger = [...dialog.querySelectorAll('[role="combobox"]')].find(c => c.textContent === 'The teamlead')!
  act(() => { trigger.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true })) })
  const you = [...document.querySelectorAll('[role="option"]')].find(o => o.textContent === 'You')!
  act(() => { you.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })) })
  await save()
  expect(editIntent).toHaveBeenLastCalledWith('i', { findings: 'user' })
})

it("who decides an intent's findings, changed elsewhere while its edit dialog is open, is shown and not sent back", async () => {
  const { IntentAct } = await import('./acts')
  const intent = {
    id: 'i', project: 'p', no: 1, title: 'Draft', goal: 'Goal', state: 'draft' as const, rank: 1, size: null,
    machine: null, brief: null, lead: { harness: 'remote', model: null }, supersedes: null, split_from: null, close_note: null,
  }
  root = createRoot(document.createElement('div'))
  const draw = (findings: 'teamlead' | 'user') => act(async () => root.render(<IntentAct act="edit" intent={{ ...intent, findings }} machines={[]} onClose={() => {}} />))
  await draw('teamlead')
  const dialog = document.querySelector('[role="dialog"]')!
  const whose = () => [...dialog.querySelectorAll('[role="combobox"]')].map(c => c.textContent)
  expect(whose()).toContain('The teamlead')
  await draw('user')
  expect(whose()).toContain('You')
  await act(async () => [...dialog.querySelectorAll('button')].find(b => b.textContent === 'Save')!.click())
  expect(editIntent).not.toHaveBeenCalled()
})

it("an intent's edit sends what was changed in it alone: not a goal changed elsewhere since, and no size as none", async () => {
  const { IntentAct } = await import('./acts')
  const intent = {
    id: 'i', project: 'p', no: 1, title: 'Draft', goal: 'Goal', state: 'draft' as const, rank: 1, size: 'M' as const,
    machine: null, brief: 'Brief', lead: { harness: 'remote', model: null }, supersedes: null, split_from: null, close_note: null, findings: 'teamlead' as const,
  }
  root = createRoot(document.createElement('div'))
  const draw = (over: object) => act(async () => root.render(<IntentAct act="edit" intent={{ ...intent, ...over }} machines={[]} onClose={() => {}} />))
  await draw({})
  const dialog = document.querySelector('[role="dialog"]')!
  const pick = async (now: string, to: string) => {
    const trigger = [...dialog.querySelectorAll('[role="combobox"]')].find(c => c.textContent === now)!
    act(() => { trigger.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true })) })
    const o = [...document.querySelectorAll('[role="option"]')].find(o => o.textContent === to)!
    act(() => { o.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })) })
  }
  const save = () => act(async () => [...dialog.querySelectorAll('button')].find(b => b.textContent === 'Save')!.click())
  await draw({ title: 'Renamed', goal: 'Another goal', size: 'S', brief: 'Another brief' })
  await pick('The teamlead', 'You')
  await save()
  expect(editIntent).toHaveBeenLastCalledWith('i', { findings: 'user' })
  await pick('S', 'none')
  await save()
  expect(editIntent).toHaveBeenLastCalledWith('i', { size: null, findings: 'user' })
})

it('remove_one_harness keeps the saved value visible without offering it in the picker', async () => {
  const dialog = await settings({ harness: 'absent', model: 'saved' })
  const trigger = dialog.querySelector('[role="combobox"]')!
  expect(trigger.textContent).toBe('absent')
  act(() => { trigger.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true })) })
  expect([...document.querySelectorAll('[role="option"]')].map(o => o.textContent)).toEqual(['alpha', 'codex', 'remote'])
})

// What was done in the form (`pick` a decider, `type` in a field), what another tab wrote before or after it, and what is sent.
type Did = ['pick', 'You' | 'The teamlead'] | ['type', 'Title' | 'Goal' | 'Delegation note', string] | ['live', object]
// As `intent add` and `intent edit` keep them: word for word.
const SPACED = { title: ' Draft', goal: '    first line\n    second line', brief: ' Brief\n' }
it.each<[string, Did[], object | null, object?]>([
  ['nothing', [], null],
  ['nothing, and changed elsewhere', [['live', { title: 'Renamed', goal: 'Another goal', brief: 'Another', findings: 'user' }]], null],
  ['a pick', [['pick', 'You']], { findings: 'user' }],
  ['a pick taken back', [['pick', 'You'], ['pick', 'The teamlead']], null],
  ['a pick taken back, then changed elsewhere', [['pick', 'You'], ['pick', 'The teamlead'], ['live', { findings: 'user' }]], null],
  ['a pick that another tab made too', [['pick', 'You'], ['live', { findings: 'user' }]], null],
  ['a pick after a change elsewhere', [['live', { findings: 'user' }], ['pick', 'The teamlead']], { findings: 'teamlead' }],
  ['spaces at the ends', [['type', 'Title', 'Draft '], ['type', 'Goal', ' Goal\n']], null],
  ['a title taken back, then changed elsewhere', [['type', 'Title', 'Draft 2'], ['type', 'Title', 'Draft'], ['live', { title: 'Renamed' }]], null],
  ['a title', [['type', 'Title', ' Draft 2 '], ['live', { goal: 'Another goal' }]], { title: 'Draft 2' }],
  ['a note emptied', [['type', 'Delegation note', '']], { brief: '' }],
  ['nothing, of texts with spaces at their ends', [], null, SPACED],
  ['a pick, of texts with spaces at their ends', [['pick', 'You']], { findings: 'user' }, SPACED],
  ['a title, of texts with spaces at their ends', [['type', 'Title', 'Draft 2']], { title: 'Draft 2' }, SPACED],
])("an intent's edit sends a field only when it was changed here and what it would send is not what the intent has now: %s", async (_, did, sent, had = {}) => {
  const { IntentAct } = await import('./acts')
  let intent = {
    id: 'i', project: 'p', no: 1, title: 'Draft', goal: 'Goal', state: 'draft' as const, rank: 1, size: 'M' as const,
    machine: null, brief: 'Brief', lead: { harness: 'remote', model: null }, supersedes: null, split_from: null, close_note: null, findings: 'teamlead' as const,
    ...had,
  }
  root = createRoot(document.createElement('div'))
  const draw = () => act(async () => root.render(<IntentAct act="edit" intent={intent} machines={[]} onClose={() => {}} />))
  await draw()
  const dialog = document.querySelector('[role="dialog"]')!
  for (const d of did) {
    if (d[0] === 'live') {
      intent = { ...intent, ...d[1] }
      await draw()
    } else if (d[0] === 'pick') {
      const trigger = [...dialog.querySelectorAll('[role="combobox"]')].find(c => ['You', 'The teamlead'].includes(c.textContent!))!
      act(() => { trigger.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true })) })
      const o = [...document.querySelectorAll('[role="option"]')].find(o => o.textContent === d[1])!
      act(() => { o.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })) })
    } else {
      const box = [...dialog.querySelectorAll('label')].find(l => l.textContent!.startsWith(d[1]))!
      const field = (box.querySelector('input, textarea') ?? document.getElementById(box.htmlFor)) as HTMLInputElement
      act(() => {
        Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field), 'value')!.set!.call(field, d[2])
        field.dispatchEvent(new Event('input', { bubbles: true }))
      })
    }
  }
  await act(async () => [...dialog.querySelectorAll('button')].find(b => b.textContent === 'Save')!.click())
  if (sent) expect(editIntent).toHaveBeenCalledExactlyOnceWith('i', sent)
  else expect(editIntent).not.toHaveBeenCalled()
})

it.each(['here', 'gone'])('reopen on the original machine (%s) or choose another', async machine => {
  const { IntentAct } = await import('./acts')
  const intent = {
    id: 'i', project: 'p', no: 1, title: 'Export', goal: 'Goal', state: 'done' as const, rank: 1, size: null,
    machine, brief: null, lead: { harness: 'remote', model: null }, supersedes: null, split_from: null, close_note: null, findings: 'teamlead' as const,
  }
  const choices = [machines[0], machines[1], { ...machines[2], connected: false }]
  root = createRoot(document.createElement('div'))
  await act(async () => root.render(
    <LiveContext.Provider value={new Live({ hidden: () => false }, () => 0)}>
      <IntentAct act="reopen" intent={intent} machines={choices} onClose={() => {}} />
    </LiveContext.Provider>,
  ))
  const dialog = document.querySelector('[role="dialog"]')!
  expect(dialog).not.toBeNull()
  expect(dialog.textContent).toContain('Reopen i1')
  expect(dialog.textContent).toContain('More tasks go into the same intent.')
  const trigger = dialog.querySelector('[role="combobox"]')!
  const submit = dialog.querySelector<HTMLButtonElement>('[type="submit"]')!
  const original = machine === 'here'
  const same = 'The teamlead continues its conversation'
  expect(trigger.textContent).toBe(original ? 'desk (original machine)' : 'Pick a machine')
  expect(submit.disabled).toBe(!original)
  if (original) expect(dialog.textContent!.indexOf(same)).toBeGreaterThan(dialog.textContent!.indexOf(trigger.textContent!))
  else expect(dialog.textContent).not.toContain(same)
  expect(dialog.textContent).not.toContain('Another machine means')
  expect(dialog.textContent).not.toContain('If you move back')
  if (!original) expect(dialog.textContent).toContain('The original machine, old, was removed.')
  act(() => { trigger.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true })) })
  const options = [...document.querySelectorAll('[role="option"]')]
  expect(options[0].textContent).toBe(original ? 'desk (original machine)' : 'server')
  expect(options[0].hasAttribute('data-disabled')).toBe(false)
  const server = options.find(o => o.textContent === 'server')!
  act(() => { server.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })) })
  expect(dialog.textContent).not.toContain(same)
  expect(dialog.textContent).toContain('Another machine means a new conversation')
  expect(dialog.textContent!.includes('If you move back')).toBe(original)
  expect(submit.disabled).toBe(false)
  vi.mocked(startTeamAgain).mockRejectedValueOnce(new Refused(422, { kind: 'invalid', code: 'work.teamlead_still_closing', message: 'refused', params: {} }))
  await act(async () => submit.click())
  expect(startTeamAgain).toHaveBeenLastCalledWith('i', { reopen: { machine: 'away' } })
  expect(dialog.querySelector('[role="alert"]')?.textContent).toContain('The teamlead has not closed yet.')
})

// Its harness was changed since it last ran (W10): there is no conversation of it to go on with. The
// channel's foot does not know what it ran, and reads it.
it.each(['given', 'read'])('reopen on the original machine under another harness than it ran (%s) says so', async how => {
  const { IntentAct, ReopenDialog } = await import('./acts')
  const intent = {
    id: 'i', project: 'p', no: 1, title: 'Export', goal: 'Goal', state: 'done' as const, rank: 1, size: null,
    machine: 'here', brief: null, lead: { harness: 'alpha', model: null }, supersedes: null, split_from: null, close_note: null, findings: 'teamlead' as const,
  }
  const draw = async (ran: string) => {
    vi.mocked(agent).mockResolvedValue({ id: 'l', harness: ran } as Agent)
    root = createRoot(document.createElement('div'))
    await act(async () => root.render(
      <LiveContext.Provider value={new Live({ hidden: () => false }, () => 0)}>
        {how === 'given' ? <IntentAct act="reopen" intent={intent} machines={machines} ran={ran} onClose={() => {}} /> : <ReopenDialog intent={intent} machines={machines} onClose={() => {}} />}
      </LiveContext.Provider>,
    ))
    const text = document.querySelector('[role="dialog"]')!.textContent!
    return [text.includes('The teamlead continues its conversation'), text.includes('Another harness means a new conversation, without the earlier one.')]
  }
  expect(await draw('codex')).toEqual([false, true])
  act(() => root.unmount())
  expect(await draw('alpha')).toEqual([true, false])
})

// W10: what a teamlead that has ended goes on with at its next start, by what is picked. `ran`: the
// harness its last start ran, whose session it is, whatever the intent's lead was changed to since.
it.each([
  { state: 'draft', machine: null, ran: undefined, offered: ['alpha', 'codex', 'remote'], codex: null, noModel: null, alpha: null },
  { state: 'delegated', machine: 'here', ran: 'codex', offered: ['alpha', 'codex'], codex: 'same', noModel: 'model', alpha: 'other' },
  { state: 'delegated', machine: 'here', ran: 'alpha', offered: ['alpha', 'codex'], codex: 'other', noModel: 'other', alpha: 'model' },
  { state: 'done', machine: 'here', ran: 'codex', offered: ['alpha', 'codex'], codex: 'same', noModel: 'model', alpha: 'other' },
  // Its machine removed, it can only be reopened on another, where no conversation of it is.
  { state: 'done', machine: 'gone', ran: 'codex', offered: ['alpha', 'codex', 'remote'], codex: 'other', noModel: 'other', alpha: 'other' },
  // Never started: there is no conversation to speak of.
  { state: 'delegated', machine: 'here', ran: null, offered: ['alpha', 'codex'], codex: null, noModel: null, alpha: null },
] as const)('W10 of a $state intent on $machine that ran $ran', async ({ state, machine, ran, offered, codex, noModel, alpha }) => {
  const { IntentAct } = await import('./acts')
  const intent = {
    id: 'i', project: 'p', no: 1, title: 'Export', goal: 'Goal', state, rank: 1, size: null,
    machine, brief: null, lead: { harness: 'codex', model: 'one' }, supersedes: null, split_from: null, close_note: null, findings: 'teamlead' as const,
  }
  root = createRoot(document.createElement('div'))
  await act(async () => root.render(<IntentAct act="lead" intent={intent} machines={machines} ran={ran} onClose={() => {}} />))
  const dialog = document.querySelector('[role="dialog"]')!
  const says = {
    same: 'The next start continues the same conversation, with this model.',
    model: 'The next start continues the same conversation, with the model it last used.',
    other: 'The next start begins a new conversation, without the old one. The tasks and messages stay.',
  }
  const said = () => Object.entries(says).filter(([, text]) => dialog.textContent!.includes(text)).map(([k]) => k)
  expect(said()).toEqual(codex ? [codex] : [])
  const model = dialog.querySelector('input')!
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(model, '')
    model.dispatchEvent(new Event('input', { bubbles: true }))
  })
  expect(said()).toEqual(noModel ? [noModel] : [])
  // The empty field says the same as the sentence.
  expect(model.placeholder).toBe(noModel === 'model' ? 'The model it last used' : 'The harness’s default')
  const trigger = dialog.querySelector('[role="combobox"]')!
  act(() => { trigger.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true })) })
  const options = [...document.querySelectorAll('[role="option"]')]
  expect(options.map(o => o.textContent)).toEqual(offered)
  act(() => { options[0]!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })) })
  expect(said()).toEqual(alpha ? [alpha] : [])
  await act(async () => dialog.querySelector<HTMLButtonElement>('[type="submit"]')!.click())
  expect(setLead).toHaveBeenLastCalledWith('i', { harness: 'alpha', model: null })
})

/** The field labelled `name` in the part of a dialog `at` is in: its harness, or its model. */
const labelled = (at: Element, name: string) => at.querySelector<HTMLElement>(`#${CSS.escape([...at.querySelectorAll('label')].find(l => l.textContent === name)!.htmlFor)}`)!
const modelOf = (at: Element) => (labelled(at, 'Model') as HTMLInputElement).value
const pickHarness = (at: Element, name: string) => {
  act(() => { labelled(at, 'Harness').dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true })) })
  const option = [...document.querySelectorAll('[role="option"]')].find(o => o.textContent === name)!
  act(() => { option.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })) })
}

// A model is one harness's: another would be started with a name it does not know.
it.each(['lead', 'supersede', 'split', 'new intent', 'new project'] as const)('another harness empties the model, and the saved one brings its own back: %s', async where => {
  const { AddProject, IntentAct, NewIntent } = await import('./acts')
  const saved = { harness: 'codex', model: 'one' }
  const intent = {
    id: 'i', project: 'p', no: 1, title: 'Export', goal: 'Goal', state: 'draft' as const, rank: 1, size: null,
    machine: null, brief: null, lead: saved, supersedes: null, split_from: null, close_note: null, findings: 'teamlead' as const,
  }
  const of: Project = { id: 'p', title: 'First', state: 'open', manager: saved, lead: saved }
  root = createRoot(document.createElement('div'))
  await act(async () => root.render(
    <LiveContext.Provider value={new Live({ hidden: () => false }, () => 0)}>
      {where === 'new project' ? <AddProject open onOpenChange={() => {}} />
        : where === 'new intent' ? <NewIntent open project={of} machines={machines} onOpenChange={() => {}} />
          : <IntentAct act={where} intent={intent} machines={machines} onClose={() => {}} />}
    </LiveContext.Provider>,
  ))
  const fields = document.querySelectorAll('[role="dialog"] fieldset')
  expect(fields).toHaveLength(where === 'new project' ? 2 : 1)
  for (const at of fields) {
    // A new project has nothing saved: what was typed for the first harness does not come back.
    const back = where === 'new project' ? '' : 'one'
    if (where === 'new project') {
      pickHarness(at, 'codex')
      const model = labelled(at, 'Model')
      act(() => {
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(model, 'one')
        model.dispatchEvent(new Event('input', { bubbles: true }))
      })
    }
    expect(modelOf(at)).toBe('one')
    pickHarness(at, 'alpha')
    expect([labelled(at, 'Harness').textContent, modelOf(at)]).toEqual(['alpha', ''])
    pickHarness(at, 'codex')
    expect([labelled(at, 'Harness').textContent, modelOf(at)]).toEqual(['codex', back])
  }
})

it('W2: another harness empties the model; the one last saved here brings its own back, and then nothing is sent', async () => {
  const dialog = await settings({ harness: 'codex', model: 'one' })
  const at = dialog.querySelector('section fieldset')!
  const save = () => act(async () => [...dialog.querySelectorAll('button')].find(b => b.textContent === 'Save')!.click())
  vi.mocked(editProject).mockClear()
  pickHarness(at, 'remote')
  pickHarness(at, 'codex')
  expect(modelOf(at)).toBe('one')
  await save()
  expect(editProject).not.toHaveBeenCalled()
  pickHarness(at, 'remote')
  await save()
  expect(editProject).toHaveBeenCalledExactlyOnceWith('p', { manager: { harness: 'remote', model: null } })
  // The dialog stays open: what is saved is that now, and the first model is gone.
  pickHarness(at, 'codex')
  expect(modelOf(at)).toBe('')
})
