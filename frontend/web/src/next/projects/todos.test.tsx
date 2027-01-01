// A project's to-dos (page.md 6.1, W18, W18a): the open ones in rank order with who added
// them; archive asks nothing; the user's start picks the new draft; a refusal shows in its row;
// the archived ones are read only when their fold opens, each with "restore".
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import type { Agent, Todo } from '../api/wire'
import { Live } from '../api/live'
import { LiveContext } from '../api/useLive'
import { Todos } from './Todos'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const svc = vi.hoisted(() => {
  const svc = {
    open: [] as Todo[],
    archived: [] as Todo[],
    archivedReads: 0,
    posts: [] as [string, ...unknown[]][],
    refuse: null as unknown,
    /** What a write waits for before it is answered. */
    wait: null as Promise<never> | null,
    went: [] as unknown[],
    post: (name: string) => async (...args: unknown[]) => {
      svc.posts.push([name, ...args])
      await svc.wait
      if (svc.refuse !== null) throw svc.refuse
      return name === 'startTodo' ? { todo: {}, intent: { id: 'new-intent' }, card: 'c' } : { todo: {} }
    },
  }
  return svc
})
vi.mock('../api/calls', () => ({
  todos: async () => ({ items: svc.open, archived: svc.archived.length }),
  archivedTodos: async () => {
    svc.archivedReads++
    return svc.archived
  },
  putOff: async () => ({ items: [] }),
  liveAgents: async () => [{ id: 'mgr-id', name: 'mgr' } as Agent, { id: 'odd-id', name: 'w \u202Eone' } as Agent],
  closedAgents: async () => [],
  addTodo: svc.post('addTodo'),
  editTodo: svc.post('editTodo'),
  rankTodo: svc.post('rankTodo'),
  archiveTodo: svc.post('archiveTodo'),
  restoreTodo: svc.post('restoreTodo'),
  startTodo: svc.post('startTodo'),
}))
vi.mock('../app/route', () => ({ go: (a: unknown) => svc.went.push(a) }))

const todo = (id: string, rank: number, over: Partial<Todo> = {}): Todo => ({
  id, project: 'p', title: `title ${id}`, text: '', size: null, rank, added_by: { kind: 'user' }, state: 'open', intent: null,
  created_at: '2026-11-28 09:00:00', updated_at: '2026-11-28 09:00:00', ...over,
})

let root: Root, host: HTMLDivElement, live: Live
beforeEach(() => {
  svc.open = []
  svc.archived = []
  svc.archivedReads = 0
  svc.posts = []
  svc.refuse = null
  svc.wait = null
  svc.went = []
  live = new Live({ hidden: () => false }, () => 0)
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
  document.body.innerHTML = ''
})

const show = async () => {
  await act(async () => root.render(<LiveContext.Provider value={live}><Todos project="p" /></LiveContext.Provider>))
  await act(async () => {})
}
const row = (id: string) => host.querySelector<HTMLElement>(`[data-todo="${id}"]`)!
const button = (within: ParentNode, text: string) => [...within.querySelectorAll('button')].find(b => b.textContent === text)!

describe("a project's to-dos", () => {
  it('lists the open ones in the order read, each with its size and who added it', async () => {
    svc.open = [todo('a', 1, { size: 'M' }), todo('b', 2, { added_by: { kind: 'agent', agent: 'mgr-id' } }), todo('c', 3, { added_by: { kind: 'agent', agent: '0192abcd-0000-7000-8000-000000000000' } })]
    await show()
    expect([...host.querySelectorAll('[data-open-todos] > li')].map(l => l.getAttribute('data-todo'))).toEqual(['a', 'b', 'c'])
    expect(row('a').querySelector('[data-size]')!.textContent).toBe('M')
    expect(row('a').querySelector('[data-added-by]')!.textContent).toMatch(/^you · /)
    expect(row('b').querySelector('[data-added-by]')!.textContent).toMatch(/^mgr · /)
    expect(row('c').querySelector('[data-added-by]')!.textContent).toMatch(/^0192abcd · /)
    expect(host.textContent).toContain('3 to-dos')
  })

  it('draws a title and a text another wrote as text: a direction control is shown, not obeyed', async () => {
    const odd = { kind: 'agent', agent: 'odd-id' } as const
    svc.open = [todo('a', 1, { title: 'fix \u202Etxt.exe', text: 'by \u202Ehand', added_by: odd })]
    svc.archived = [todo('x', 9, { state: 'archived', title: 'old \u202Eone', text: 'its \u202Etext', added_by: odd })]
    await show()
    expect(row('a').textContent).toContain('fix ⟨U+202E⟩txt.exe')
    expect(row('a').textContent).toContain('by ⟨U+202E⟩hand')
    expect(row('a').querySelector('[data-added-by]')!.textContent).toContain('w ⟨U+202E⟩one')
    await act(async () => host.querySelector<HTMLButtonElement>('[data-archived] > button')!.click())
    await act(async () => {})
    expect(row('x').textContent).toContain('old ⟨U+202E⟩one')
    expect(row('x').textContent).toContain('its ⟨U+202E⟩text')
    expect(row('x').textContent).toContain('w ⟨U+202E⟩one')
    expect(host.textContent).not.toContain('\u202E')
  })

  // What is typed in the form opened on `had`, which another changed meanwhile, and what is sent.
  const had = { title: ' First ', text: 'as it was\n', size: 'M' as const }
  it.each<[string, Partial<Record<'Title' | 'A few sentences', string>>, object | null]>([
    ['a title', { Title: ' Second ' }, { title: 'Second' }],
    ['a text', { 'A few sentences': 'another' }, { text: 'another' }],
    ['a title put back', { Title: ' First ' }, null],
    ['nothing', {}, null],
  ])('an edit sends only what was changed in it since it opened: %s', async (_, typed, sent) => {
    svc.open = [todo('a', 1, had)]
    await show()
    await act(async () => row('a').querySelector<HTMLButtonElement>('[aria-label^="Actions of"]')!.click())
    await act(async () => button(document.body, 'Edit').click())
    const form = row('a').querySelector('[data-todo-form="edit"]')!
    svc.open = [todo('a', 1, { title: 'Theirs', text: 'theirs', size: 'S' })]
    await act(async () => live.first())
    for (const [label, value] of Object.entries(typed)) {
      const field = document.getElementById([...form.querySelectorAll('label')].find(l => l.textContent === label)!.htmlFor) as HTMLInputElement
      act(() => {
        Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field), 'value')!.set!.call(field, value)
        field.dispatchEvent(new Event('input', { bubbles: true }))
      })
    }
    await act(async () => button(form, 'Save').click())
    expect(svc.posts).toEqual(sent ? [['editTodo', 'a', sent]] : [])
    expect(host.querySelector('[data-todo-form]')).toBeNull()
  })

  it("archives from the row's menu without asking", async () => {
    svc.open = [todo('a', 1)]
    await show()
    await act(async () => row('a').querySelector<HTMLButtonElement>('[aria-label="Actions of title a"]')!.click())
    await act(async () => button(document.body, 'Archive').click())
    expect(svc.posts).toEqual([['archiveTodo', 'a']])
    expect(document.querySelector('[role="dialog"]')).toBeNull()
  })

  it("the user's start picks the new draft", async () => {
    svc.open = [todo('a', 1)]
    await show()
    await act(async () => row('a').querySelector<HTMLButtonElement>('[data-start]')!.click())
    expect(svc.posts).toEqual([['startTodo', 'a']])
    expect(svc.went).toEqual([{ kind: 'intent', project: 'p', intent: 'new-intent' }])
  })

  it('a refused start shows the refusal in its row, and moves nothing', async () => {
    svc.open = [todo('a', 1), todo('b', 2)]
    svc.refuse = new Error('refused')
    await show()
    await act(async () => row('a').querySelector<HTMLButtonElement>('[data-start]')!.click())
    expect(row('a').querySelector('[role="alert"]')).not.toBeNull()
    expect(row('b').querySelector('[role="alert"]')).toBeNull()
    expect(svc.went).toEqual([])
  })

  it('Alt+↑ on a row sends its new rank; on the first row nothing', async () => {
    svc.open = [todo('a', 1), todo('b', 2)]
    await show()
    const key = (id: string, k: string) => row(id).querySelector('button')!.dispatchEvent(new KeyboardEvent('keydown', { key: k, altKey: true, bubbles: true }))
    await act(async () => key('a', 'ArrowUp'))
    expect(svc.posts).toEqual([])
    await act(async () => key('b', 'ArrowUp'))
    expect(svc.posts).toEqual([['rankTodo', 'b', { rank: 0 }]])
  })

  it('takes no second move until the order the first made is shown', async () => {
    svc.open = [todo('a', 1), todo('b', 2), todo('c', 3)]
    await show()
    const key = (id: string, k: string) => row(id).querySelector('button')!.dispatchEvent(new KeyboardEvent('keydown', { key: k, altKey: true, bubbles: true }))
    await act(async () => key('a', 'ArrowDown'))
    expect(svc.posts.length).toBe(1)
    const [, , rank] = svc.posts[0] as [string, string, number]
    // The write answered; the list is not read again yet: a move from the old order waits.
    await act(async () => key('a', 'ArrowDown'))
    expect(svc.posts.length).toBe(1)
    // The list read again shows the order the write made: the next move goes.
    svc.open = [todo('b', 2), todo('a', rank), todo('c', 3)]
    await act(() => new Promise(r => setTimeout(r, 250)))
    await act(async () => live.notice({ kinds: ['projects'] }))
    await act(() => new Promise(r => setTimeout(r, 50)))
    await act(async () => key('a', 'ArrowDown'))
    expect(svc.posts.length).toBe(2)
  })

  it('waits once per move: the row moved back by another later stops nothing', async () => {
    svc.open = [todo('a', 1), todo('b', 2), todo('c', 3)]
    await show()
    const key = (id: string, k: string) => row(id).querySelector('button')!.dispatchEvent(new KeyboardEvent('keydown', { key: k, altKey: true, bubbles: true }))
    const read = async () => {
      await act(() => new Promise(r => setTimeout(r, 250)))
      await act(async () => live.notice({ kinds: ['projects'] }))
      await act(() => new Promise(r => setTimeout(r, 50)))
    }
    await act(async () => key('a', 'ArrowDown'))
    const [, , rank] = svc.posts[0] as [string, string, number]
    // Shown where the write put it: the wait is over.
    svc.open = [todo('b', 2), todo('a', rank), todo('c', 3)]
    await read()
    // Another moved it back to its old rank: no move of the list waits on that.
    svc.open = [todo('a', 1), todo('b', 2), todo('c', 3)]
    await read()
    await act(async () => key('b', 'ArrowDown'))
    expect(svc.posts.length).toBe(2)
  })

  it('adds one with its title, text and size', async () => {
    await show()
    await act(async () => host.querySelector<HTMLButtonElement>('[data-add-todo]')!.click())
    const form = host.querySelector<HTMLFormElement>('[data-todo-form="add"]')!
    const title = form.querySelector('input')!
    await act(async () => {
      const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!
      set.call(title, 'Export as Markdown')
      title.dispatchEvent(new Event('input', { bubbles: true }))
    })
    await act(async () => form.requestSubmit())
    expect(svc.posts).toEqual([['addTodo', 'p', { title: 'Export as Markdown', text: '', size: null }]])
    expect(host.querySelector('[data-todo-form]')).toBeNull()
  })

  it('reads the archived ones only when their fold opens; restore sends one POST', async () => {
    svc.open = [todo('a', 1)]
    svc.archived = [todo('x', 9, { state: 'archived', text: 'whole text' })]
    await show()
    expect(svc.archivedReads).toBe(0)
    expect(host.textContent).toContain('archived (1)')
    await act(async () => host.querySelector<HTMLButtonElement>('[data-archived] > button')!.click())
    await act(async () => {})
    expect(svc.archivedReads).toBe(1)
    expect(row('x').textContent).toContain('whole text')
    expect(row('x').querySelector('[data-start]')).toBeNull()
    await act(async () => row('x').querySelector<HTMLButtonElement>('[data-restore]')!.click())
    expect(svc.posts).toEqual([['restoreTodo', 'x']])
  })
})

it('an open menu offers archive again once a start on its way is refused', async () => {
  svc.open = [todo('a', 1)]
  let refuse!: (e: Error) => void
  svc.wait = new Promise((_, no) => (refuse = no))
  await show()
  await act(async () => row('a').querySelector<HTMLButtonElement>('[data-start]')!.click())
  await act(async () => row('a').querySelector<HTMLButtonElement>('[aria-label="Actions of title a"]')!.click())
  const archive = button(document.body, 'Archive')
  await act(async () => archive.click())
  expect(archive.disabled).toBe(true)
  expect(svc.posts).toEqual([['startTodo', 'a']])
  svc.wait = null
  await act(async () => refuse(new Error('refused')))
  expect(row('a').querySelector('[role="alert"]')).not.toBeNull()
  await act(async () => archive.click())
  expect(svc.posts).toEqual([['startTodo', 'a'], ['archiveTodo', 'a']])
})
