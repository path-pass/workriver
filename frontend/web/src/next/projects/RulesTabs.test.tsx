// The three texts of a project's rules as the window shows them (page.md 4): a draft for
// each, the suggestion as the tab was opened with it, the save refused from an older window.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { Refused } from '../api/client'
import type { Audience, ProjectRules, Rules } from '../api/wire'
import { useWritings } from './rules'
import { RulesTabs } from './RulesTabs'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const acts = vi.hoisted(() => ({ rules: vi.fn(), saveRules: vi.fn(), answerRules: vi.fn() }))
vi.mock('../api/calls', () => acts)

const SINCE = '2026-12-30T05:02:00.000Z'
const text = (audience: Audience, over: Partial<Rules> = {}): Rules => ({ audience, version: 0, text: '', since: null, suggestion: null, ...over })
const suggestion = (no: number, body: string) => ({ id: `s${no}`, no, text: body, agent: 'a1', message: `m${no}` })
const rules = (over: Partial<Record<Audience, Partial<Rules>>> = {}): ProjectRules => ({
  items: (['everyone', 'leads', 'manager'] as const).map(a => text(a, over[a])),
  most: 16_384,
})
const IN_FORCE = { version: 3, text: 'one\ntwo', since: SINCE }
const changed = (no: number) => new Refused(422, { kind: 'invalid', code: 'projects.rules_changed', params: { no: String(no) }, message: '' })
const tooLong = new Refused(422, { kind: 'invalid', code: 'projects.rules_too_long', params: { most: '1' }, message: '' })
const outdated = new Refused(422, { kind: 'invalid', code: 'projects.rules_outdated', params: {}, message: '' })

let host: HTMLElement
let root: Root
const message = vi.fn()
beforeEach(() => {
  for (const f of [acts.rules, acts.saveRules, acts.answerRules, message]) f.mockReset()
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

/** The page, which holds what is written, and the window while it is open. */
function Page({ rules, at }: { rules?: ProjectRules; at?: Audience }) {
  const writing = useWritings()
  return rules && <RulesTabs project="p" rules={rules} at={at} writing={writing} who={id => (id === 'a1' ? 'mgr' : undefined)} onMessage={message} />
}
const draw = (r: ProjectRules, at?: Audience) => act(async () => root.render(<Page rules={r} at={at} />))
const close = () => act(async () => root.render(<Page />))

const tab = (name: string) => [...host.querySelectorAll<HTMLElement>('[role="tab"]')].find(b => b.textContent!.startsWith(name))!
const pick = (name: string) => act(async () => void tab(name).dispatchEvent(new MouseEvent('mousedown', { bubbles: true, button: 0 })))
const panel = () => host.querySelector<HTMLElement>('[role="tabpanel"]:not([hidden])')!
const field = () => panel().querySelector('textarea')!
const button = (name: string) => [...panel().querySelectorAll('button')].find(b => b.textContent === name)
const press = (name: string, init: MouseEventInit = { detail: 1 }) => act(async () => void button(name)!.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, ...init })))
const type = (value: string) =>
  act(async () => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(field(), value)
    field().dispatchEvent(new Event('input', { bubbles: true }))
  })
/** The next call of `f` is answered when the test says so. */
const later = (f: { mockReturnValueOnce: (p: Promise<unknown>) => unknown }) => {
  let answer = (_: unknown) => {}
  let refuse = answer
  f.mockReturnValueOnce(new Promise((yes, no) => { [answer, refuse] = [yes, no] }))
  return { answer, refuse }
}
const unsaved = () => tab('Everyone').textContent!.includes('not saved')
/** The version that the next save says it takes the place of. */
const from = async () => {
  acts.saveRules.mockRejectedValueOnce(new Error('cut'))
  await press('Save')
  return acts.saveRules.mock.lastCall![1].on
}
const lines = () => [...panel().querySelectorAll('[data-line]')].map(l => l.textContent)

describe('the tabs', () => {
  it('each says who reads it, its version and since when, and opens on the one asked for', async () => {
    await draw(rules({ leads: IN_FORCE, manager: { version: 4, since: SINCE } }), 'leads')
    expect(tab('Running the work').getAttribute('aria-selected')).toBe('true')
    expect(panel().textContent).toContain('Read by the manager and the teamleads.')
    expect(panel().textContent).toMatch(/Version 3, in force since .*2026/)
    expect(panel().textContent).toContain('No password or token.')
    expect(field().value).toBe('one\ntwo')
    await pick('Everyone')
    expect(panel().textContent).toContain('None yet')
    await pick('The manager')
    expect(panel().textContent).toMatch(/Version 4, no rules since .*2026/)
  })

  it('without one asked for, the first', async () => {
    await draw(rules())
    expect(tab('Everyone').getAttribute('aria-selected')).toBe('true')
  })

  it('marks the one whose suggestion is open', async () => {
    await draw(rules({ manager: { suggestion: suggestion(1, 'x') } }))
    expect(tab('Everyone').textContent).toBe('Everyone')
    expect(tab('The manager').textContent).toContain('suggestion')
  })

  it('says how much room is left once less than a tenth is, as the brief counts it', async () => {
    await draw({ ...rules(), most: 100 })
    await type('x'.repeat(88))
    expect(panel().textContent).not.toContain('%')
    // A quote takes two bytes, a Chinese character three.
    await type('x'.repeat(85) + '"规')
    expect(panel().textContent).toContain('8% of the room is left')
    await type('x'.repeat(104))
    expect(panel().textContent).toContain('6% too long')
    // One that just fits, and what is not stored of it: the white space at its end.
    await type('x'.repeat(98) + '\n')
    expect(panel().textContent).toContain('0% of the room is left')
    expect(field().value).toBe('x'.repeat(98) + '\n')
  })
})

describe('the drafts', () => {
  it('one for each text, kept through another tab and through closing, and said on its tab', async () => {
    await draw(rules({ everyone: IN_FORCE }))
    await type('one\ntwo\nthree')
    await pick('The manager')
    expect(field().value).toBe('')
    await type('for it')
    expect(tab('Everyone').textContent).toContain('not saved')
    await close()
    await draw(rules({ everyone: IN_FORCE }))
    expect(field().value).toBe('one\ntwo\nthree')
    expect(tab('The manager').textContent).toContain('not saved')
    expect(tab('Running the work').textContent).not.toContain('not saved')
  })

  it('an emptied text is one too, also after a save from elsewhere', async () => {
    await draw(rules({ everyone: IN_FORCE }))
    await type('')
    await close()
    await draw(rules({ everyone: { ...IN_FORCE, version: 4, text: 'theirs' } }))
    expect(field().value).toBe('')
    acts.saveRules.mockRejectedValue(changed(4))
    await press('Save')
    // The version it was started from, not the one in force now.
    expect(acts.saveRules).toHaveBeenCalledWith('p', { audience: 'everyone', on: 3, text: '' })
  })

  it('a text written back as it was is none; Discard takes one away', async () => {
    await draw(rules({ everyone: IN_FORCE }))
    expect(button('Save')!.disabled).toBe(true)
    await type('one')
    await type('one\ntwo')
    expect(unsaved()).toBe(false)
    await type('one')
    await press('Discard my changes')
    expect(field().value).toBe('one\ntwo')
    expect(unsaved()).toBe(false)
  })

  it('without one, the field follows the text in force', async () => {
    await draw(rules({ everyone: IN_FORCE }))
    await draw(rules({ everyone: { ...IN_FORCE, version: 4, text: 'theirs' } }))
    expect(field().value).toBe('theirs')
  })
})

describe('the save', () => {
  it('sends the version it was started from, and the field shows what was stored', async () => {
    await draw(rules({ everyone: IN_FORCE }))
    await type('mine  ')
    acts.saveRules.mockResolvedValue(rules({ everyone: { version: 4, text: 'mine', since: SINCE } }))
    await press('Save')
    expect(acts.saveRules).toHaveBeenCalledWith('p', { audience: 'everyone', on: 3, text: 'mine  ' })
    expect(field().value).toBe('mine')
    expect(panel().textContent).toContain('Version 4')
    expect(unsaved()).toBe(false)
    await draw(rules({ everyone: { version: 5, text: 'theirs', since: SINCE } }))
    expect(field().value).toBe('theirs')
  })

  it('keeps what is written while it is on its way, from the version it makes', async () => {
    await draw(rules({ everyone: IN_FORCE }))
    await type('mine')
    let answer = (_: ProjectRules) => {}
    acts.saveRules.mockReturnValue(new Promise(r => { answer = r }))
    await press('Save')
    await type('mine and more')
    await act(async () => answer(rules({ everyone: { version: 4, text: 'mine', since: SINCE } })))
    expect(field().value).toBe('mine and more')
    expect(await from()).toBe(4)
  })

  it('refused from an older window: the text stays, and the present one is shown beside it', async () => {
    await draw(rules({ everyone: IN_FORCE }))
    await type('one\nmine')
    acts.saveRules.mockRejectedValueOnce(changed(4))
    await press('Save')
    expect(panel().textContent).toContain('version 4 is in force. Yours are not saved')
    expect(field().value).toBe('one\nmine')
    acts.rules.mockResolvedValue(rules({ everyone: { version: 4, text: 'one\ntheirs', since: SINCE } }))
    await press('Show the present text')
    expect(panel().textContent).toContain('From version 4')
    expect(lines()).toEqual([' one', '-theirs', '+mine'])
    expect(field().value).toBe('one\nmine')
    // The user has read it: the next save takes its place.
    acts.saveRules.mockResolvedValue(rules({ everyone: { version: 5, text: 'one\nmine', since: SINCE } }))
    await press('Save')
    expect(acts.saveRules).toHaveBeenLastCalledWith('p', { audience: 'everyone', on: 4, text: 'one\nmine' })
    expect(lines()).toEqual([])
  })

  describe('takes the place of no version that was not shown', () => {
    const THEIRS = rules({ everyone: { version: 4, text: 'one\ntheirs', since: SINCE } })
    const refused = async () => {
      await draw(rules({ everyone: IN_FORCE }))
      await type('one\nmine')
      acts.saveRules.mockRejectedValue(changed(4))
      await press('Save')
    }

    it('the window closed before the present text came', async () => {
      await refused()
      const present = later(acts.rules)
      await press('Show the present text')
      await close()
      await act(async () => present.answer(THEIRS))
      await draw(THEIRS)
      expect(lines()).toEqual([])
      await press('Save')
      expect(acts.saveRules).toHaveBeenLastCalledWith('p', { audience: 'everyone', on: 3, text: 'one\nmine' })
    })

    it('the comparison goes with the window, and what is written beside it does not', async () => {
      await refused()
      acts.rules.mockResolvedValue(THEIRS)
      await press('Show the present text')
      await type('one\nmine, too')
      await press('Save')
      expect(acts.saveRules).toHaveBeenLastCalledWith('p', { audience: 'everyone', on: 4, text: 'one\nmine, too' })
      await close()
      await draw(THEIRS)
      expect(field().value).toBe('one\nmine, too')
      await press('Save')
      expect(acts.saveRules).toHaveBeenLastCalledWith('p', { audience: 'everyone', on: 3, text: 'one\nmine, too' })
      expect(panel().textContent).toContain('version 4 is in force. Yours are not saved')
    })

    it('the comparison ends with the save beside it, and what was written meanwhile goes on from its version', async () => {
      await refused()
      acts.rules.mockResolvedValue(THEIRS)
      await press('Show the present text')
      const saved = later(acts.saveRules)
      await press('Save')
      await type('one\nmine, too')
      await act(async () => saved.answer(rules({ everyone: { version: 5, text: 'one\nmine', since: SINCE } })))
      expect(lines()).toEqual([])
      expect(await from()).toBe(5)
    })

    it('beside the comparison, the text shown is none of the user’s, and the one from before is', async () => {
      await refused()
      acts.rules.mockResolvedValue(THEIRS)
      await press('Show the present text')
      await type('one\ntwo')
      expect(unsaved()).toBe(true)
      await type('one\ntheirs')
      expect(unsaved()).toBe(false)
      // Written from the text shown in the field now, with no comparison left beside it.
      await type('one\ntheirs, and mine')
      expect(lines()).toEqual([])
      expect(await from()).toBe(4)
    })

    it('another window wrote before this save was read back', async () => {
      await draw(rules({ everyone: IN_FORCE }))
      await type('mine')
      const saved = later(acts.saveRules)
      await press('Save')
      await type('mine and more')
      await act(async () => saved.answer(rules({ everyone: { version: 5, text: 'theirs', since: SINCE } })))
      expect(field().value).toBe('mine and more')
      acts.saveRules.mockRejectedValue(changed(5))
      await press('Save')
      expect(acts.saveRules).toHaveBeenLastCalledWith('p', { audience: 'everyone', on: 3, text: 'mine and more' })
    })
  })

  describe('loses nothing that is written while it is on its way', () => {
    const FIRST = rules({ everyone: { version: 1, text: 'first', since: SINCE } })
    const sending = async () => {
      await draw(rules())
      await type('first')
      const saved = later(acts.saveRules)
      await press('Save')
      return saved
    }

    it('the text from before it', async () => {
      const saved = await sending()
      await type('')
      await act(async () => saved.answer(FIRST))
      expect(field().value).toBe('')
      expect(await from()).toBe(1)
    })

    it('in a window closed and opened again', async () => {
      const saved = await sending()
      await close()
      await draw(rules())
      await type('')
      await act(async () => saved.answer(FIRST))
      await draw(FIRST)
      expect(field().value).toBe('')
      expect(await from()).toBe(1)
    })

    it('and a window opened again sends nothing once it is saved, before the page has read it', async () => {
      const saved = await sending()
      await close()
      await draw(rules())
      expect(field().value).toBe('first')
      await act(async () => saved.answer(FIRST))
      expect(unsaved()).toBe(false)
      expect(button('Save')!.disabled).toBe(true)
    })

    it('nor while a second one is, which begins when the first has ended, whichever window began it', async () => {
      const first = await sending()
      await close()
      await draw(rules())
      await type('second')
      const second = later(acts.saveRules)
      await press('Save')
      expect(acts.saveRules).toHaveBeenCalledOnce()
      await act(async () => first.refuse(new Error('cut')))
      await press('Save')
      await type('')
      await act(async () => second.answer(rules({ everyone: { version: 1, text: 'second', since: SINCE } })))
      expect(field().value).toBe('')
      expect(await from()).toBe(1)
    })

    it.each([
      ['another version is in force', changed(1)],
      // It may have been written all the same.
      ['the answer was lost', new Error('cut')],
      ['it was too long', tooLong],
    ])('the text from before it, and %s', async (_, why) => {
      const saved = await sending()
      await type('')
      await act(async () => saved.refuse(why))
      expect(field().value).toBe('')
      expect(unsaved()).toBe(true)
      expect(await from()).toBe(0)
    })

    it('the text in force is none of the user’s by the next key after a refusal, which goes with it, and when it is what was saved', async () => {
      const refused = await sending()
      await type('')
      await act(async () => refused.refuse(tooLong))
      await type(' ')
      expect(panel().querySelector('[role="alert"]')).not.toBeNull()
      await type('')
      expect(unsaved()).toBe(false)
      expect(panel().querySelector('[role="alert"]')).toBeNull()
      await type('first  ')
      const saved = later(acts.saveRules)
      await press('Save')
      await type('first')
      await act(async () => saved.answer(FIRST))
      expect(unsaved()).toBe(false)
    })
  })
})

describe('a suggestion', () => {
  const one = rules({ everyone: { ...IN_FORCE, suggestion: suggestion(4, 'one\n2') } })
  const other = rules({ everyone: { ...IN_FORCE, suggestion: suggestion(5, 'another') } })

  it('stands above the field, its change whole, its answers below the end of it', async () => {
    await draw(one)
    expect(panel().textContent).toContain('mgr suggests this change.')
    expect(lines()).toEqual([' one', '-two', '+2'])
    const order = [...panel().querySelectorAll('[data-changes], button, textarea')].map(e => e.textContent === '' ? 'field' : e.hasAttribute('data-changes') ? 'change' : e.textContent)
    expect(order).toEqual(['See its message', 'change', 'Accept', 'Decline', 'Edit', 'one\ntwo', 'Save'])
    await press('See its message')
    expect(message).toHaveBeenCalledWith('m4')
  })

  it.each([['Accept', true], ['Decline', false]] as const)('%s answers it by its id', async (name, accept) => {
    await draw(one)
    acts.answerRules.mockResolvedValue(accept ? rules({ everyone: { version: 4, text: 'one\n2', since: SINCE } }) : rules({ everyone: IN_FORCE }))
    await press(name)
    expect(acts.answerRules).toHaveBeenCalledExactlyOnceWith('s4', accept)
    expect(lines()).toEqual([])
    expect(field().value).toBe(accept ? 'one\n2' : 'one\ntwo')
  })

  it('a joiner that makes no emoji shows its mark in the change, and Edit puts none into the field', async () => {
    await draw(rules({ everyone: { suggestion: suggestion(1, 'cat ©\u200d®') } }))
    expect(lines()).toEqual(['+cat ©⟨U+200D⟩®'])
    await press('Edit')
    expect(field().value).toBe('cat ©\u200d®')
    acts.saveRules.mockResolvedValue(rules({ everyone: { version: 2, text: 'cat ©\u200d®', since: SINCE } }))
    await press('Save')
    expect(acts.saveRules).toHaveBeenCalledWith('p', { audience: 'everyone', on: 0, text: 'cat ©\u200d®' })
    // The user's own save ended it.
    expect(panel().textContent).not.toContain('suggest')
  })

  it('Edit takes no text of the user’s away', async () => {
    await draw(one)
    await type('mine')
    expect(panel().textContent).not.toContain('first save or discard')
    await press('Edit')
    expect(field().value).toBe('mine')
    expect(panel().textContent).toContain('first save or discard')
    await press('Discard my changes')
    await press('Edit')
    expect(field().value).toBe('one\n2')
  })

  it.each([
    ['another suggestion', other],
    ['another text in force', rules({ everyone: { ...IN_FORCE, version: 5, text: 'theirs', suggestion: suggestion(4, 'one\n2') } })],
    ['its answer from elsewhere', rules({ everyone: IN_FORCE })],
  ])('stays as it was read when %s comes, and no longer takes an answer', async (_, after) => {
    await draw(one)
    await draw(after)
    expect(lines()).toEqual([' one', '-two', '+2'])
    expect(panel().textContent).toContain('This suggestion no longer stands.')
    expect(button('Accept')!.disabled).toBe(true)
    expect(button('Decline')!.disabled).toBe(true)
  })

  it('stays so while another tab is looked at', async () => {
    await draw(one)
    await draw(other)
    await pick('The manager')
    await pick('Everyone')
    expect(lines()).toEqual([' one', '-two', '+2'])
    expect(button('Accept')!.disabled).toBe(true)
  })

  it('a button opens the present one, and the keyboard goes to its beginning', async () => {
    await draw(one)
    await draw(other)
    await press('Show the present one')
    expect(lines()).toEqual(['-one', '-two', '+another'])
    expect(document.activeElement).toBe(panel().querySelector('section p'))
    acts.answerRules.mockResolvedValue(rules({ everyone: { version: 5, text: 'another', since: SINCE } }))
    await press('Accept')
    expect(acts.answerRules).toHaveBeenCalledExactlyOnceWith('s5', true)
  })

  it('with none to follow it, it is put away', async () => {
    await draw(one)
    await draw(rules({ everyone: { version: 5, text: 'theirs', since: SINCE } }))
    await press('Put it away')
    expect(panel().querySelector('[data-changes]')).toBeNull()
    expect(panel().textContent).not.toContain('no longer stands')
  })

  it('one that comes while the tab is open is drawn when the user asks for it', async () => {
    await draw(rules({ everyone: IN_FORCE }))
    await draw(one)
    expect(lines()).toEqual([])
    expect(button('Accept')).toBeUndefined()
    await press('Show it')
    expect(lines()).toEqual([' one', '-two', '+2'])
  })

  it('a tab first opened after it came shows it at once', async () => {
    await draw(rules())
    await draw(rules({ manager: { suggestion: suggestion(1, 'x') } }))
    await pick('The manager')
    expect(lines()).toEqual(['+x'])
  })

  it('the second click of a double click answers nothing', async () => {
    await draw(one)
    await press('Accept', { detail: 2 })
    await press('Decline', { detail: 2 })
    expect(acts.answerRules).not.toHaveBeenCalled()
  })

  it('pressed with the keyboard it is answered', async () => {
    await draw(one)
    acts.answerRules.mockResolvedValue(rules({ everyone: IN_FORCE }))
    // What a browser sends for Enter and Space on a button.
    await press('Decline', { detail: 0 })
    expect(acts.answerRules).toHaveBeenCalledExactlyOnceWith('s4', false)
  })

  it('replaced between the press and the answer: what was read is what was answered, and the next one waits', async () => {
    await draw(one)
    let refuse = (_: unknown) => {}
    acts.answerRules.mockReturnValue(new Promise((_, r) => { refuse = r }))
    await press('Accept')
    await draw(other)
    await act(async () => refuse(outdated))
    expect(acts.answerRules).toHaveBeenCalledExactlyOnceWith('s4', true)
    expect(panel().textContent).toContain('This suggestion no longer stands.')
    expect(lines()).toEqual([' one', '-two', '+2'])
    expect(button('Accept')!.disabled).toBe(true)
  })

  it('refused before the page has read why: the refusal says it', async () => {
    await draw(one)
    acts.answerRules.mockRejectedValue(outdated)
    await press('Accept')
    expect(panel().querySelector('[role="alert"]')!.textContent).toContain('another text took its place')
    await draw(other)
    expect(panel().querySelector('[role="alert"]')).toBeNull()
  })

  it('accepted while another comes: the other is not drawn in its place', async () => {
    await draw(one)
    const next = rules({ everyone: { version: 4, text: 'one\n2', since: SINCE, suggestion: suggestion(5, 'another') } })
    acts.answerRules.mockResolvedValue(next)
    await press('Accept')
    expect(button('Accept')).toBeUndefined()
    await draw({ ...next })
    expect(lines()).toEqual([])
    expect(panel().textContent).toContain('A change was suggested.')
  })

  it('an open one stays when the user saves the text that is in force', async () => {
    await draw(one)
    await type('one\ntwo ')
    acts.saveRules.mockResolvedValue({ ...one })
    await press('Save')
    expect(field().value).toBe('one\ntwo')
    expect(button('Accept')!.disabled).toBe(false)
  })
})
