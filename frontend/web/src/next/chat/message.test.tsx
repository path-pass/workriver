// A message's row (page.md 7.1) and the page's drawing of the ids in its text (3.4).
import i18n from 'i18next'
import { act, type ContextType } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import type { Message } from '../api/messages'
import type { Agent, Names } from '../api/wire'
import { Unreachable } from '../api/client'
import { ShowWork } from '../app/showConversation'
import { ListedRow, MessageRow, PendingContext, RowContext } from './Message'
import { Opened, OpenedContext } from './opened'
import { Outbox, pendingId } from './outbox'
import { RefsContext, type Lookup } from './refs'

const full = vi.fn()
const shown = vi.fn()
vi.mock('../api/calls', () => ({ message: (id: string) => full(id) }))
const moved: unknown[] = []
vi.mock('../app/route', () => ({ go: (a: unknown) => void moved.push(a), goToView: (a: unknown) => void moved.push(a), goToTask: (project: string, t: { id: string; intent: string }) => void moved.push({ kind: 'intent', project, intent: t.intent, task: t.id }) }))

const T = 'aaaaaaaa-0000-7000-8000-000000000001'
const I = 'bbbbbbbb-0000-7000-8000-000000000002'
const A = 'cccccccc-0000-7000-8000-000000000003'
const GONE = 'dddddddd-0000-7000-8000-000000000004'
const OLD = 'eeeeeeee-0000-7000-8000-000000000005'

const names: Names = {
  [T]: { kind: 'task', name: 'i14#5', title: '冲突提示', project: 'p2', intent: I, earlier: false },
  [I]: { kind: 'intent', name: 'i14', title: 'offline', project: 'p2', earlier: false },
  [A]: { kind: 'agent', name: 'worker-3' },
  [GONE]: { kind: 'not_here' },
  [OLD]: { kind: 'task', name: 'i9#2', title: 'old', project: 'p1', intent: I, earlier: true },
}
const agent = (id: string, name: string, role: Agent['role'], intent: string | null): Agent => ({
  id, machine: 'm', project: 'p1', intent, role, name, harness: 'codex', model: null, generation: 1, turn: 0, state: 'idle', state_since_ms: 0,
  unusable_reason: null, unusable_since_ms: null, started_by: null, start_error: null, runs_model: null, runs_version: null, closed_generation: null, blind: null, start_again: false, situation: { row: 'idle' },
})
const agents = new Map([[A, agent(A, 'worker-3', 'worker', I)], ['lead', agent('lead', 'lead-1', 'teamlead', I)]])

function message(over: Partial<Message>): Message {
  return {
    id: 'm1', project: 'p1', place: { channel: { kind: 'intent', id: I }, root: null }, author: { kind: 'user' }, kind: 'text', text: 'x', long: false,
    record: null, recipient: 'teamlead', created_at: new Date().toISOString(), pos: 1, replies: null, replies_shown: null, draft: null, attachments: [], ...over,
  }
}

let host: HTMLDivElement, root: Root
beforeEach(() => {
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  moved.splice(0)
  full.mockReset()
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

async function draw(m: Message, lookup: Partial<Lookup> = {}, openThread?: (r: string) => void, pending: ContextType<typeof PendingContext> = null) {
  await act(async () => {
    root.render(
      <TooltipProvider>
        <RefsContext.Provider value={{ project: 'p1', names, agents, ...lookup }}>
          <RowContext.Provider value={{ openThread }}>
            <PendingContext.Provider value={pending}>
              <OpenedContext.Provider value={new Opened()}>
                <ShowWork.Provider value={shown}><MessageRow m={m} at={false} /></ShowWork.Provider>
              </OpenedContext.Provider>
            </PendingContext.Provider>
          </RowContext.Provider>
        </RefsContext.Provider>
      </TooltipProvider>,
    )
  })
  // The Markdown renderer is loaded when first shown.
  await vi.waitFor(() => expect(host.querySelector('.md')).not.toBeNull())
}

describe("the page's drawing of an id (3.4)", () => {
  it('draws every reference and bare id in prose as its chip; a click goes where the chip leads', async () => {
    await draw(message({ text: `see <#task:${T}>, ${I} and <@agent:${A}>; ask <@human>` }))
    const chips = [...host.querySelectorAll('[data-chip]')].map(c => [c.getAttribute('data-chip'), c.textContent])
    expect(chips).toEqual([['task', 'i14#5 冲突提示'], ['intent', 'i14 offline'], ['agent', 'W3worker-3'], ['human', 'You']])
    expect(host.querySelector('.md')!.textContent).not.toContain(T)
    ;(host.querySelector('[data-chip="task"]') as HTMLButtonElement).click()
    ;(host.querySelector('[data-chip="intent"]') as HTMLButtonElement).click()
    ;(host.querySelector('[data-chip="agent"]') as HTMLButtonElement).click()
    // The project each is of, not the one the text is in.
    expect(moved).toEqual([
      { kind: 'intent', project: 'p2', intent: I, task: T },
      { kind: 'intent', project: 'p2', intent: I },
      { kind: 'intent', project: 'p1', intent: I, view: 'agents', agent: A },
    ])
    expect(shown, 'one column at a time, the work comes into view').toHaveBeenCalledTimes(3)
  })

  it('an earlier attempt keeps its name, marked; an id it may not read is "not here": 8 characters, no title, no link', async () => {
    await draw(message({ text: `${OLD} and ${GONE}` }))
    expect(host.querySelector('[data-chip="task"]')!.textContent).toBe('i9#2 old · earlier attempt')
    const gone = host.querySelector('[data-chip="not_here"]')!
    expect(gone.textContent).toBe('dddddddd not here')
    expect(gone.tagName).toBe('SPAN')
    expect(gone.querySelector('a, button, [title]')).toBeNull()
  })

  it("a task's and an intent's title, cut in the sentence, is whole on focus; an agent's name is never cut and has no hint", async () => {
    await draw(message({ text: `${OLD} and <@agent:${A}>` }))
    const focus = (kind: string) => act(async () => host.querySelector<HTMLElement>(`[data-chip="${kind}"]`)!.focus())
    await focus('task')
    expect(document.querySelector('[role="tooltip"]')?.textContent).toBe('i9#2 old · earlier attempt')
    await focus('agent')
    expect(document.querySelector('[role="tooltip"]')).toBeNull()
  })

  it('an id inside code is shown as written, with what it names as its hint on hover and focus', async () => {
    await draw(message({ text: `run \`workriver task show ${T}\`\n\n\`\`\`\nx ${GONE}\n\`\`\`` }))
    const hints = [...host.querySelectorAll('.id-hint')]
    expect(hints.map(h => [h.textContent, h.getAttribute('data-hint'), h.getAttribute('tabindex')])).toEqual([
      [T, 'task', '0'],
      [GONE, 'not_here', '0'],
    ])
    expect(host.querySelector('[data-chip]')).toBeNull()
  })

  it('a reader with no map (a blind worker) sees the ids as written', async () => {
    await draw(message({ text: `see <#task:${T}> and ${I}` }), { names: undefined })
    expect(host.querySelector('[data-chip]')).toBeNull()
    expect(host.querySelector('.md')!.textContent).toBe(`see <#task:${T}> and ${I}`)
  })
})

describe('a message (7.1)', () => {
  it("names an agent author by its mark, name and role, and its recipient as a chip", async () => {
    await draw(message({ author: { kind: 'agent', agent: A }, recipient: 'human' }))
    const head = host.querySelector('[data-message] > div')!.textContent!
    expect(head).toContain('worker-3worker')
    expect(host.querySelector('[data-recipient]')!.textContent).toBe('→ You')
  })

  it("its links are the web's only: another scheme or a path of this origin is its text", async () => {
    await draw(message({ text: '[m](mailto:a@b.example) [p](/api/sign-out) [w](http://127.0.0.1:47820/u3/4) [h](https://a.example/)' }))
    expect([...host.querySelectorAll('.md a')].map(a => [a.getAttribute('href'), a.getAttribute('target')])).toEqual([
      ['http://127.0.0.1:47820/u3/4', '_blank'],
      ['https://a.example/', '_blank'],
    ])
  })

  it('the user is "you"; the system a quieter line with no mark', async () => {
    await draw(message({ author: { kind: 'system' }, recipient: null }))
    expect(host.querySelector('[data-message]')!.className).toContain('text-ink-2')
    expect(host.querySelector('.who')).toBeNull()
    expect(host.querySelector('[data-recipient]')).toBeNull()
  })

  it('a long message shows its beginning and "show all", which reads it whole', async () => {
    full.mockResolvedValue({ message: message({ text: `the whole ${T}`, long: false }), names })
    await draw(message({ text: 'the beginning', long: true }))
    expect(host.querySelector('.md')!.textContent).toBe('the beginning')
    await act(async () => (host.querySelector('[data-show-all]') as HTMLButtonElement).click())
    expect(full).toHaveBeenCalledWith('m1')
    await vi.waitFor(() => expect(host.querySelector('.md')!.textContent).toBe('the whole i14#5 冲突提示'))
    expect(host.querySelector('[data-show-all]')).toBeNull()
  })

  it('"reply in thread" with the count, on a channel\'s message only', async () => {
    const opened: string[] = []
    await draw(message({ replies: 3 }), {}, r => void opened.push(r))
    const b = host.querySelector('[data-reply]') as HTMLButtonElement
    expect(b.textContent).toBe('3 replies')
    b.click()
    expect(opened).toEqual(['m1'])
    await draw(message({ place: { channel: { kind: 'intent', id: I }, root: 'r' } }), {}, r => void opened.push(r))
    expect(host.querySelector('[data-reply]')).toBeNull()
  })
})

describe('a topic (7.1)', () => {
  const two = { text: 'The parser keeps each row once. It reads them back.' }
  const drawn = () => [host.querySelector('[data-message]')!.hasAttribute('data-talk-block'), host.querySelector('.md-first')?.textContent]

  it('in a channel is a block with its first sentence as its heading; what workriver says lies on the ground', async () => {
    await draw(message(two), {}, () => {})
    expect(drawn()).toEqual([true, 'The parser keeps each row once.'])
    await draw(message({ ...two, kind: 'system', author: { kind: 'system' } }), {}, () => {})
    expect(drawn()).toEqual([false, undefined])
  })

  it('in its thread is no block and keeps its heading; a reply has none', async () => {
    await draw(message(two))
    expect(drawn()).toEqual([false, 'The parser keeps each row once.'])
    await draw(message({ ...two, place: { channel: { kind: 'intent', id: I }, root: 'r' } }))
    expect(drawn()).toEqual([false, undefined])
  })

  it.each([
    [`<#task:${T}>. Other details follow.`, 'i14#5 冲突提示.'],
    [`See <#task:${T}>. This is the body.`, 'See i14#5 冲突提示.'],
    [`先看 <#task:${T}>。后面是正文。`, '先看 i14#5 冲突提示。'],
  ])('a reference is long enough for a heading: %s', async (text, first) => {
    await draw(message({ text }), {}, () => {})
    expect(drawn()).toEqual([true, first])
  })

  it('just sent is a block already', async () => {
    const pending = { outbox: new Outbox(vi.fn()), get: () => undefined }
    await draw(message({ ...two, id: pendingId('d1'), draft: 'd1' }), {}, () => {}, pending)
    expect(drawn()).toEqual([true, 'The parser keeps each row once.'])
  })

  it('of a long message, a link whose address is not in what was read is as written, and a link once "show all" has the rest', async () => {
    const beginning = 'See [the plan][1] before you start. Then begin.'
    full.mockResolvedValue({ message: message({ text: `${beginning}\n\n${'A line of it.\n'.repeat(400)}\n[1]: https://example.invalid/plan` }), names })
    await draw(message({ text: beginning, long: true }), {}, () => {})
    expect(drawn()).toEqual([true, 'See [the plan][1] before you start.'])
    expect(host.querySelector('.md a')).toBeNull()
    await act(async () => (host.querySelector('[data-show-all]') as HTMLButtonElement).click())
    await vi.waitFor(() => expect(host.querySelector('.md-first a')?.getAttribute('href')).toBe('https://example.invalid/plan'))
    expect(drawn()).toEqual([true, 'See the plan before you start.'])
  })
})

describe('unread replies (7.1)', () => {
  const said: [string, string][] = [['en', '3 replies · unread'], ['zh-CN', '3 条回复 · 有未读'], ['ja', '返信 3 件 · 未読あり']]
  it.each(said)('are said beside the count, in %s, and nothing of the last reply', async (lng, words) => {
    await i18n.changeLanguage(lng)
    try {
      const opened: string[] = []
      await draw(message({ replies: 3, replies_shown: 3, replies_unread: true }), {}, r => void opened.push(r))
      const b = host.querySelector('[data-reply]') as HTMLButtonElement
      expect(b.textContent).toBe(words)
      b.click()
      expect(opened).toEqual(['m1'])
      // Read: the count alone.
      await draw(message({ replies: 3, replies_shown: 3 }), {}, () => {})
      expect(host.querySelector('[data-reply]')!.textContent).toBe(words.split(' · ')[0])
      expect(host.querySelector('[data-unread]')).toBeNull()
    } finally {
      await i18n.changeLanguage('en')
    }
  })
})

describe('a post not written yet', () => {
  it('held ("not sent yet") or refused, its row offers the same two acts: send again, remove', async () => {
    const send = vi.fn().mockRejectedValueOnce(new Unreachable()).mockRejectedValueOnce(new Error('no')).mockResolvedValue({})
    const outbox = new Outbox(send)
    const m = message({ id: pendingId('d1'), draft: 'd1', text: 'hello' })
    outbox.add({ draft: 'd1', message: m, post: async () => ({ to: { channel: 'intent', id: I }, text: 'hello', draft: 'd1', files: [] }) })
    const drawRow = () => draw(m, {}, undefined, { outbox, get: d => outbox.snapshot().find(p => p.draft === d) })
    await new Promise(r => setTimeout(r, 0))
    await drawRow()
    const acts = () => [...host.querySelectorAll('[data-not-sent] > span.flex button')].map(b => b.textContent)
    expect(host.querySelector('[data-not-sent]')!.getAttribute('data-not-sent')).toBe('held')
    expect(acts()).toEqual(['send again', 'remove'])
    await act(async () => (host.querySelector('[data-not-sent] button') as HTMLButtonElement).click())
    await new Promise(r => setTimeout(r, 0))
    await drawRow()
    expect(host.querySelector('[data-not-sent]')!.getAttribute('data-not-sent')).toBe('refused')
    expect(acts()).toEqual(['send again', 'remove'])
    expect(send).toHaveBeenCalledTimes(2)
  })
})

describe('a row that cannot be drawn (wire.md 3)', () => {
  it('a card that throws is one row saying so with its id, logged; the rows around it draw', async () => {
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {})
    const rows = [
      message({ id: 'before', text: 'the row before' }),
      // A kind the page has no arm for: the card throws (Records.tsx's default arm).
      message({ id: 'broken', kind: 'system', author: { kind: 'system' }, record: { kind: 'no_such_kind', id: 'x' } as unknown as Message['record'] }),
      message({ id: 'after', text: 'the row after' }),
    ]
    await act(async () => {
      root.render(
        <TooltipProvider>
          <RefsContext.Provider value={{ project: 'p1', names, agents }}>
            <RowContext.Provider value={{}}>
              <OpenedContext.Provider value={new Opened()}>
                {rows.map(m => (
                  <ListedRow key={m.id} m={m} at={false} />
                ))}
              </OpenedContext.Provider>
            </RowContext.Provider>
          </RefsContext.Provider>
        </TooltipProvider>,
      )
    })
    await vi.waitFor(() => expect(host.querySelectorAll('.md').length).toBe(2))
    const unshown = host.querySelectorAll('[data-unshown]')
    expect(unshown.length).toBe(1)
    expect(unshown[0]!.getAttribute('data-message')).toBe('broken')
    expect(unshown[0]!.textContent).toContain('broken')
    expect(host.textContent).toContain('the row before')
    expect(host.textContent).toContain('the row after')
    expect(logged.mock.calls.some(c => String(c[0]).includes('message broken cannot be shown'))).toBe(true)
    logged.mockRestore()
  })
})
