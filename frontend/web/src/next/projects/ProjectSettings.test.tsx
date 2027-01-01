import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { Refused } from '../api/client'
import * as calls from '../api/calls'
import { editIntent, editProject, setLead, startTeamAgain } from '../api/calls'
import { Live } from '../api/live'
import { LiveContext } from '../api/useLive'
import type { Harness, Machine, Model, Project } from '../api/wire'
import { ProjectSettings } from './ProjectSettings'
import { projectLevel, tick } from './sources'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

vi.mock('../api/calls', () => ({ project: vi.fn(async () => ({ repositories: [] })), sidebar: async () => ({ items: [] }), machines: async () => ({ items: machines, this: 'here' }), editProject: vi.fn(), editIntent: vi.fn(), setLead: vi.fn(), startTeamAgain: vi.fn() }))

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
let read: { project?: Project; began: number } = { began: 0 }
/** `p` as a read of it says that begins now, or `began` before; the same again: no read since. */
const draw = (p: Project, open = true, began = p === read.project ? read.began : tick()) => act(async () => root.render(
  <LiveContext.Provider value={new Live({ hidden: () => false }, () => 0)}>
    <ProjectSettings open={open} project={p} began={(read = { project: p, began }).began} machines={machines} manager={row} onOpenChange={() => {}} />
  </LiveContext.Provider>,
))
async function settings(manager: Model = { harness: 'codex', model: null }, at: typeof row = placed) {
  project = { id: 'p', title: 'First', state: 'open', manager, lead: { harness: 'alpha', model: null }, merge_yes: 'user' }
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

// The switch of the user's yes. It shows what is recorded, so a press that is refused moves nothing.
const ON = 'Each new merge request needs your yes in a merge gate. Requests already made go on.'
const OFF = 'New merge requests without a merge gate do not need your yes, but a version you said no to still does. Requests already made go on. A merge gate still waiting for you blocks its merge; the team may drop the gate.'
const dialogs = () => [...document.querySelectorAll('[role="dialog"]')]
const general = () => dialogs()[0]!.querySelector('[aria-label="General"]')!
const mergeYes = () => [...general().querySelectorAll('label')].find(l => l.textContent === 'Merges need your yes')!.querySelector<HTMLButtonElement>('[role="switch"]')!
const shown = () => ({ on: mergeYes().getAttribute('aria-checked') === 'true', says: [ON, OFF].filter(s => general().textContent!.includes(s)) })
const press = (b: HTMLButtonElement) => act(async () => b.click())
const answer = (name: string) => press([...dialogs()[1]!.querySelectorAll('button')].find(b => b.textContent === name)!)
async function recorded(merge_yes: Project['merge_yes']) {
  await settings()
  await draw((project = { ...project, merge_yes }))
  vi.mocked(editProject).mockReset().mockImplementation(async (_, edit) => ({ project: { ...project, ...edit } }) as Awaited<ReturnType<typeof editProject>>)
}

it('turning on that a merge needs your yes is saved by the press, with no question', async () => {
  await recorded('none')
  expect(shown()).toEqual({ on: false, says: [OFF] })
  await press(mergeYes())
  expect(dialogs()).toHaveLength(1)
  expect(editProject).toHaveBeenCalledExactlyOnceWith('p', { merge_yes: 'user' })
  await draw({ ...project, merge_yes: 'user' })
  expect(shown()).toEqual({ on: true, says: [ON] })
})

it('turning it off asks once: cancelled, nothing is sent; confirmed, it is saved', async () => {
  await recorded('user')
  expect(shown()).toEqual({ on: true, says: [ON] })
  await press(mergeYes())
  expect(dialogs()[1]!.textContent).toContain('Turn off "Merges need your yes"?' + OFF)
  await answer('Cancel')
  expect(dialogs()).toHaveLength(1)
  expect(editProject).not.toHaveBeenCalled()
  expect(shown()).toEqual({ on: true, says: [ON] })
  await press(mergeYes())
  await answer('Turn off')
  expect(dialogs()).toHaveLength(1)
  expect(editProject).toHaveBeenCalledExactlyOnceWith('p', { merge_yes: 'none' })
})

it.each([['user', 'none'], ['none', 'user']] as const)('once saved it shows what was recorded, also while the read after it has no answer, and then what is read (%s to %s)', async (was, now) => {
  await recorded(was)
  const before = shown()
  await press(mergeYes())
  if (was === 'user') await answer('Turn off')
  const after = { on: now === 'user', says: [now === 'user' ? ON : OFF] }
  expect(shown()).toEqual(after)
  // The read that should follow fails: the page keeps the project it had, here and when the settings are opened again.
  await draw(project)
  expect(shown()).toEqual(after)
  await draw(project, false)
  await draw(project)
  expect(shown()).toEqual(after)
  // Another window turned it back.
  await draw({ ...project, merge_yes: was })
  expect(shown()).toEqual(before)
})

it.each([['user', 'none'], ['none', 'user']] as const)('a read begun before the save and answered after it does not take it back, also when the next one fails (%s to %s)', async (was, now) => {
  await recorded(was)
  const before = shown()
  vi.mocked(calls.project).mockImplementation(async () => ({ project: { ...project, merge_yes: was }, manager: row }) as Awaited<ReturnType<typeof calls.project>>)
  const late = projectLevel('p')
  await press(mergeYes())
  if (was === 'user') await answer('Turn off')
  const after = { on: now === 'user', says: [now === 'user' ? ON : OFF] }
  expect(shown()).toEqual(after)
  const { project: old, began } = await late
  await draw(old, true, began)
  expect(shown()).toEqual(after)
  // One begun since is newer: another window turned it back.
  const next = await projectLevel('p')
  await draw(next.project, true, next.began)
  expect(shown()).toEqual(before)
  vi.mocked(calls.project).mockImplementation(async () => ({ repositories: [] }) as never)
})

it('while one save is under way the switch takes no other, also once its question or the settings were closed, and its late answer undoes nothing', async () => {
  await recorded('user')
  let done = () => {}
  vi.mocked(editProject).mockImplementationOnce(() => new Promise(r => { done = () => r({ project: { ...project, merge_yes: 'none' } } as never) }))
  await press(mergeYes())
  await answer('Turn off')
  await answer('Cancel')
  expect(dialogs()).toHaveLength(1)
  expect(shown()).toEqual({ on: true, says: [ON] })
  // Read meanwhile: it is recorded, and its answer is still to come.
  const off = { ...project, merge_yes: 'none' as const }
  await draw(off)
  await draw(off, false)
  await draw(off)
  expect([shown(), mergeYes().disabled]).toEqual([{ on: false, says: [OFF] }, true])
  await press(mergeYes())
  expect(editProject).toHaveBeenCalledTimes(1)
  await act(async () => done())
  expect([shown(), mergeYes().disabled]).toEqual([{ on: false, says: [OFF] }, false])
  await press(mergeYes())
  expect(editProject).toHaveBeenLastCalledWith('p', { merge_yes: 'user' })
  expect(shown()).toEqual({ on: true, says: [ON] })
})

it('a change that was written and could not be read back is shown as it was sent', async () => {
  await recorded('none')
  vi.mocked(editProject).mockResolvedValueOnce({ written: {}, not_read: { kind: 'internal', code: 'made.up', message: 'made up', params: {} } } as never)
  await press(mergeYes())
  expect(shown()).toEqual({ on: true, says: [ON] })
})

it.each(['user', 'none'] as const)('a refused change of whose yes a merge needs is said where it was asked, and the switch stays (%s)', async was => {
  await recorded(was)
  const before = shown()
  vi.mocked(editProject).mockRejectedValueOnce(new Refused(422, { kind: 'invalid', code: 'made.up', message: 'made up', params: {} }))
  await press(mergeYes())
  if (was === 'user') await answer('Turn off')
  const asked = was === 'user' ? dialogs()[1]! : general()
  expect(asked.querySelector('[role="alert"]')?.textContent).toContain('made up')
  expect(shown()).toEqual(before)
  expect(mergeYes().disabled).toBe(false)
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
  const same = 'The teamlead continues its conversation, or starts a new one if that is gone or its harness was changed.'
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

// W10: what the next start keeps, one sentence that is true whatever is picked and whatever it last
// ran; none for a draft, which has run nothing.
it.each([
  { state: 'draft', machine: null, offered: ['alpha', 'codex', 'remote'] },
  { state: 'delegated', machine: 'here', offered: ['alpha', 'codex'] },
  { state: 'done', machine: 'here', offered: ['alpha', 'codex'] },
  // It can only be reopened on another machine.
  { state: 'done', machine: 'gone', offered: ['alpha', 'codex', 'remote'] },
] as const)('W10 of a $state intent on $machine', async ({ state, machine, offered }) => {
  const { IntentAct } = await import('./acts')
  const intent = {
    id: 'i', project: 'p', no: 1, title: 'Export', goal: 'Goal', state, rank: 1, size: null,
    machine, brief: null, lead: { harness: 'codex', model: 'one' }, supersedes: null, split_from: null, close_note: null, findings: 'teamlead' as const,
  }
  root = createRoot(document.createElement('div'))
  await act(async () => root.render(<IntentAct act="lead" intent={intent} machines={machines} onClose={() => {}} />))
  const dialog = document.querySelector('[role="dialog"]')!
  const says = 'The same harness goes on with its conversation if that is still there; another harness begins a new one. The tasks and messages stay.'
  const holds = () => {
    expect(dialog.textContent!.includes(says)).toBe(state !== 'draft')
    expect((labelled(dialog, 'Model') as HTMLInputElement).placeholder).toBe(state === 'draft' ? 'The harness’s default' : 'The model it last used, or the harness’s default')
  }
  holds()
  act(() => { labelled(dialog, 'Harness').dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true })) })
  const options = [...document.querySelectorAll('[role="option"]')]
  expect(options.map(o => o.textContent)).toEqual(offered)
  act(() => { options[0]!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })) })
  holds()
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
  const of: Project = { id: 'p', title: 'First', state: 'open', manager: saved, lead: saved, merge_yes: 'user' }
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
