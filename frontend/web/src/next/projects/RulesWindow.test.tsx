// The window on a project's rules and the card of a suggestion, over the page's one read of them
// (page.md 4): what is drawn follows that read, and what the user wrote outlives the window.
import { act, useContext } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Live } from '../api/live'
import { LiveContext } from '../api/useLive'
import type * as wire from '../api/wire'
import { Refused } from '../api/client'
import { shown } from '../api/messages'
import { SharedAgents } from '../chat/agents'
import { CardPlace } from '../chat/cards/Card'
import { MessageRow, RowContext } from '../chat/Message'
import { Opened, OpenedContext } from '../chat/opened'
import { RefsContext } from '../chat/refs'
import { RulesContext } from './rules'
import { RulesHome } from './RulesWindow'
import { SharedProjects } from './shared'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

/** `held`: the answers of the next saves, given when the test says so. */
const svc = vi.hoisted(() => ({ rules: {} as Record<string, unknown>, reads: [] as string[], writes: [] as unknown[][], written: undefined as unknown, held: [] as Promise<unknown>[], went: [] as string[] }))
vi.mock('../api/calls', () => ({
  rules: async (project: string) => {
    svc.reads.push(project)
    return svc.rules[project]
  },
  saveRules: async (...w: unknown[]) => {
    svc.writes.push(['save', ...w])
    return svc.held.shift() ?? svc.written
  },
  answerRules: async (...w: unknown[]) => {
    svc.writes.push(['answer', ...w])
    return svc.written
  },
  message: async (id: string) => ({ message: { id, project: 'p', record: null, place: { channel: { kind: 'project' }, root: null } } }),
}))
vi.mock('../app/route', () => ({ MOVED: 'moved', go: () => {}, goToMessage: (m: { id: string }) => void svc.went.push(m.id), goToTask: () => {}, answerable: (m: { id: string }) => m, goToAnswer: (m: { id: string }) => void svc.went.push(`the page of ${m.id}`) }))

const SINCE = '2026-12-30T05:02:00.000Z'
const suggestion = (id: string, text: string) => ({ id, no: 4, text, agent: 'a1', message: 'm1' })
const rules = (over: Partial<Record<wire.Audience, Partial<wire.Rules>>> = {}): wire.ProjectRules => ({
  items: (['everyone', 'leads', 'manager'] as const).map(audience => ({ audience, version: 0, text: '', since: null, suggestion: null, ...over[audience] })),
  most: 16_384,
})
/** A message of the project's channel whose record is version `id` of the text `audience`, as the service sends one. */
const message = (over: Partial<wire.Message> = {}, id = 's1', audience: wire.Audience = 'leads') =>
  shown(
    [{
      id: 'm1', project: 'p', kind: 'system', place: { channel: { kind: 'project', id: 'p' }, root: null }, author: { kind: 'agent', agent: 'a1' }, recipient: 'human', text: 'because of this',
      created_at: SINCE, record: { kind: 'rules', id }, attachments: [], draft: null, ...over,
    } as unknown as wire.Message],
    { tasks: {}, findings: {}, todos: {}, schedules: {}, approvals: {}, rules: { [id]: { audience } } },
  )[0]!

// The Markdown renderer is loaded when first shown: loaded before, so a card's text is there when it is drawn.
beforeAll(async () => {
  await import('@/content/Markdown')
})

let host: HTMLElement
let root: Root
let live: Live
beforeEach(() => {
  Object.assign(svc, { rules: { p: rules() }, reads: [], writes: [], written: undefined, held: [], went: [] })
  live = new Live({ hidden: () => false }, () => 0)
  live.first()
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

function Menu() {
  const { open } = useContext(RulesContext)
  return <button type="button" onClick={() => open('p')}>menu</button>
}
const manager = { id: 'a1', name: 'mgr', role: 'manager', blind: null } as unknown as wire.Agent
const agents = { byId: new Map([['a1', manager]]), error: undefined, retry: () => {} }
async function draw(...cards: ReturnType<typeof message>[]) {
  await act(async () =>
    root.render(
      <LiveContext.Provider value={live}>
        <TooltipProvider>
          <SharedProjects.Provider value={{ data: { items: [{ id: 'p', title: 'Har\u202ebor' }] } as unknown as wire.ProjectList, error: undefined, retry: () => {} }}>
            <SharedAgents.Provider value={{ project: 'p', agents }}>
              <RefsContext.Provider value={{ project: 'p', names: {}, agents: agents.byId }}>
                <RowContext.Provider value={{}}>
                  <OpenedContext.Provider value={new Opened()}>
                    <CardPlace.Provider value={{}}>
                      <RulesHome>
                        <Menu />
                        {cards.map(m => <MessageRow key={m.id} m={m} at={false} />)}
                      </RulesHome>
                    </CardPlace.Provider>
                  </OpenedContext.Provider>
                </RowContext.Provider>
              </RefsContext.Provider>
            </SharedAgents.Provider>
          </SharedProjects.Provider>
        </TooltipProvider>
      </LiveContext.Provider>,
    ),
  )
}
const press = (name: string, within: ParentNode = document) =>
  act(async () => [...within.querySelectorAll('button')].find(b => b.textContent === name || b.getAttribute('aria-label') === name)!.click())
const dialog = () => document.querySelector<HTMLElement>('[role="dialog"]')
const picked = () => dialog()!.querySelector('[role="tab"][aria-selected="true"]')!.textContent
const field = () => dialog()!.querySelector('textarea')!
const button = (name: string) => [...dialog()!.querySelectorAll('button')].find(b => b.textContent === name)
const type = (value: string) =>
  act(async () => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!.call(field(), value)
    field().dispatchEvent(new Event('input', { bubbles: true }))
  })
const noticed = () => act(async () => live.notice({ kinds: ['projects'] } as never))

describe('the window', () => {
  it('opens from the menu, on the first tab, with the project’s name; nothing is read before', async () => {
    await draw()
    expect(svc.reads).toEqual([])
    await press('menu')
    expect(svc.reads).toEqual(['p'])
    expect(dialog()!.textContent).toContain('Rules of Har⟨U+202E⟩bor')
    expect(picked()).toBe('Everyone')
  })

  it('what is written outlives it', async () => {
    await draw()
    await press('menu')
    await type('mine')
    await press('Close')
    expect(dialog()).toBeNull()
    await press('menu')
    expect(field().value).toBe('mine')
    svc.written = rules({ everyone: { version: 1, text: 'mine', since: SINCE } })
    await press('Save')
    expect(svc.writes).toEqual([['save', 'p', { audience: 'everyone', on: 0, text: 'mine' }]])
  })

  describe('closed and opened again while a save is on its way, it is in that save', () => {
    const OTHER = rules({ everyone: { version: 2, text: 'their restriction', since: SINCE } })
    let answer: (r: unknown) => void, refuse: (e: unknown) => void
    beforeEach(async () => {
      svc.held = [new Promise((yes, no) => { [answer, refuse] = [yes, no] })]
      await draw()
      await press('menu')
      await type('mine')
      await press('Save')
      await press('Close')
    })

    it('a later version is there when it ends: that one is shown, and the next key starts from it', async () => {
      svc.rules.p = OTHER
      await noticed()
      await press('menu')
      await vi.waitFor(() => expect(dialog()!.textContent).toContain('Version 2'))
      expect(field().value).toBe('mine')
      await act(async () => answer(rules({ everyone: { version: 1, text: 'mine', since: SINCE } })))
      expect(field().value).toBe('their restriction')
      await type('their restriction, and mine')
      await press('Save')
      expect(svc.writes.at(-1)).toEqual(['save', 'p', { audience: 'everyone', on: 2, text: 'their restriction, and mine' }])
    })

    it('no second one begins beside it, and what is written meanwhile stays', async () => {
      await press('menu')
      await type('')
      expect(button('Save')!.disabled).toBe(true)
      expect(button('Discard my changes')!.disabled).toBe(true)
      await act(async () => answer(rules({ everyone: { version: 1, text: 'mine', since: SINCE } })))
      expect(field().value).toBe('')
      await press('Save')
      expect(svc.writes.slice(1)).toEqual([['save', 'p', { audience: 'everyone', on: 1, text: '' }]])
    })

    it('it is refused, a later version is there, and the user has cleared the field meanwhile: it stays clear', async () => {
      svc.rules.p = OTHER
      await noticed()
      await press('menu')
      await vi.waitFor(() => expect(dialog()!.textContent).toContain('Version 2'))
      await type('')
      await act(async () => refuse(new Refused(422, { kind: 'invalid', code: 'projects.rules_too_long', params: { most: '1' }, message: '' })))
      expect(field().value).toBe('')
      await press('Save')
      expect(svc.writes.at(-1)).toEqual(['save', 'p', { audience: 'everyone', on: 0, text: '' }])
    })

    it.each(['before', 'after'] as const)('it is refused %s that: the window says so', async when => {
      const changed = new Refused(422, { kind: 'invalid', code: 'projects.rules_changed', params: { no: '2' }, message: '' })
      if (when === 'before') await act(async () => refuse(changed))
      await press('menu')
      if (when === 'after') await act(async () => refuse(changed))
      expect(dialog()!.textContent).toContain('version 2 is in force. Yours are not saved')
      expect(field().value).toBe('mine')
      expect(button('Save')!.disabled).toBe(false)
      svc.rules.p = OTHER
      await press('Show the present text')
      expect(dialog()!.textContent).toContain('From version 2')
    })
  })

  it('a notice reads again: another suggestion is not put in the place of the one being read', async () => {
    svc.rules.p = rules({ everyone: { suggestion: suggestion('s1', 'one') } })
    await draw()
    await press('menu')
    svc.rules.p = rules({ everyone: { suggestion: suggestion('s2', 'two') } })
    await noticed()
    await vi.waitFor(() => expect(dialog()!.textContent).toContain('no longer stands'))
    expect(dialog()!.querySelector('[data-changes]')!.textContent).toBe('+one')
    await press('Show the present one')
    svc.written = rules({ everyone: { version: 4, text: 'two', since: SINCE } })
    await press('Accept')
    expect(svc.writes).toEqual([['answer', 's2', true]])
  })

  it('a write that was not read back is done: its draft is gone, and no suggestion is drawn until the next read', async () => {
    svc.rules.p = rules({ everyone: { suggestion: suggestion('s1', 'one') } })
    await draw()
    await press('menu')
    await press('Edit')
    svc.written = { written: { project: 'p' }, not_read: {} }
    await press('Save')
    expect(picked()).not.toContain('not saved')
    expect(dialog()!.querySelector('[data-changes]')).toBeNull()
  })

  it('the link to the message goes there and closes the window', async () => {
    svc.rules.p = rules({ everyone: { suggestion: suggestion('s1', 'one') } })
    await draw()
    await press('menu')
    expect(dialog()!.textContent).toContain('mgr suggests this change.')
    await press('See its message')
    expect(svc.went).toEqual(['m1'])
    expect(dialog()).toBeNull()
  })
})

describe('the card', () => {
  const card = () => host.querySelector('[data-card="rules"]')!

  it('says which text it is for, that it waits, and why; it leads to its page and answers nothing itself', async () => {
    svc.rules.p = rules({ leads: { suggestion: suggestion('s1', 'one') } })
    await draw(message())
    await vi.waitFor(() => expect(card().textContent).toContain('because of this'))
    expect(card().textContent).toContain('Suggests a change to the project’s rules for running the work· Waits for your answer')
    expect([...card().querySelectorAll('button')].map(b => b.textContent)).toEqual(['answer it', 'copy id'])
    await press('answer it')
    expect(svc.went).toEqual(['the page of m1'])
    expect(document.querySelector('[role="dialog"]')).toBeNull()
    expect(svc.reads).toEqual(['p'])
  })

  it('an old one, after a later save and a reload: still of its text, and waiting no more; it opens the window on that tab', async () => {
    svc.rules.p = rules({ leads: { version: 5, text: 'theirs', since: SINCE } })
    await draw(message())
    expect(card().textContent).toContain('rules for running the work')
    expect(card().textContent).not.toContain('Waits')
    await press('see it')
    expect(picked()).toBe('Running the work')
    expect(field().value).toBe('theirs')
    // The page reads them once for the cards and the window.
    expect(svc.reads).toEqual(['p'])
  })

  it('stops waiting when a newer one takes its place', async () => {
    svc.rules.p = rules({ leads: { suggestion: suggestion('s1', 'one') } })
    await draw(message(), message({ id: 'm2', record: { kind: 'rules', id: 's2' } }, 's2'))
    const waits = () => [...host.querySelectorAll('[data-card="rules"]')].map(c => c.textContent!.includes('Waits for your answer'))
    expect(waits()).toEqual([true, false])
    svc.rules.p = rules({ leads: { suggestion: suggestion('s2', 'two') } })
    await noticed()
    await vi.waitFor(() => expect(waits()).toEqual([false, true]))
    expect(svc.reads).toEqual(['p', 'p'])
  })

  it('a notice to the manager about a version is its sentence alone', async () => {
    await draw(message({ author: { kind: 'system' }, recipient: 'manager', text: 'The user changed this project’s rules' } as never))
    await vi.waitFor(() => expect(card().textContent).toContain('The user changed'))
    expect(card().textContent).not.toContain('Suggests')
    expect([...card().querySelectorAll('button')].map(b => b.textContent)).toEqual(['copy id'])
    expect(svc.reads).toEqual([])
  })
})
