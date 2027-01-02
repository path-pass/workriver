// A question the agent does not wait for (page.md 8.4), from the card as the service writes it
// (__fixtures__/cards.json `asked`): answered on the card, by a message of the user's to that
// agent under the card's own id, in the card's thread.
import i18n from 'i18next'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import '@/i18n'
import '@/i18n/next'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Refused, Unreachable } from '../../api/client'
import type { Post } from '../../api/conversation'
import type { Message } from '../../api/messages'
import type { Agent, Question, QuestionCard } from '../../api/wire'
import { MessageRow, RowContext } from '../Message'
import { CardDraftsContext, Opened, OpenedContext } from '../opened'
import { Outboxes, OutboxesContext } from '../outbox'
import { RefsContext } from '../refs'
import fx from './__fixtures__/cards.json'

const full = vi.fn()
vi.mock('../../api/calls', () => ({ message: (id: string) => full(id) }))

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const { open, answered } = (fx as unknown as { asked: Record<'open' | 'answered', Message> }).asked
const by = (open.author as { agent: string }).agent
const agent = (state: Agent['state']): Agent => ({
  id: by, machine: 'm', project: open.project, intent: null, role: 'worker', name: 'worker-2', harness: 'codex', model: null, generation: 1, turn: 0, state, state_since_ms: 0,
  unusable_reason: null, unusable_since_ms: null, started_by: null, start_error: null, runs_model: null, runs_version: null, closed_generation: null, blind: null, start_again: false, situation: { row: 'idle' },
})
/** The card `m`, its question standing so. */
const standing = (m: Message, o: Partial<QuestionCard>): Message => ({ ...m, record: { ...m.record!, question: { ...m.record!.question!, ...o } } })
const asking = (questions: Question[]) => standing(open, { questions })

beforeAll(async () => {
  await import('@/content/Markdown')
})

let host: HTMLDivElement, root: Root, opened: Opened, drafts: Opened, posts: Post[], answer: () => Promise<unknown>, outboxes: Outboxes
beforeEach(() => {
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  opened = new Opened()
  drafts = new Opened()
  posts = []
  answer = async () => 'm1'
  outboxes = new Outboxes(p => (posts.push(p), answer()))
})
afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

/** `state` null: the agents are read, and it is not among them; `unread`: they are not read. */
async function draw(m: Message, state: Agent['state'] | null | 'unread' = 'working') {
  await act(async () => {
    root.render(
      <TooltipProvider>
        <CardDraftsContext.Provider value={drafts}>
        <OutboxesContext.Provider value={outboxes}>
          <RefsContext.Provider value={{ project: m.project, names: {}, agents: state === 'unread' ? undefined : new Map(state === null ? [] : [[by, agent(state)]]) }}>
            <RowContext.Provider value={{}}>
              <OpenedContext.Provider value={opened}>
                <MessageRow m={m} at={false} />
              </OpenedContext.Provider>
            </RowContext.Provider>
          </RefsContext.Provider>
        </OutboxesContext.Provider>
        </CardDraftsContext.Provider>
      </TooltipProvider>,
    )
  })
}
const text = () => host.querySelector('[data-message]')!.textContent!
const times = (words: string) => text().split(words).length - 1
/** What stands in it but for the keys beside "Answer". */
const bare = (e: Element) => e.textContent!.replace(/⌘↵|Ctrl\+Enter/, '')
const button = (label: string) => [...host.querySelectorAll('button')].find(b => bare(b) === label)
const click = (label: string) => act(async () => button(label)!.click())
const pick = (label: string) => act(async () => [...host.querySelectorAll('label')].find(l => l.textContent === label)!.click())
const type = (k: number, value: string) =>
  act(async () => {
    const box = host.querySelectorAll<HTMLInputElement>('input[type="text"]')[k]!
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(box, value)
    box.dispatchEvent(new Event('input', { bubbles: true }))
  })

describe('its first question is the heading of the message', () => {
  it('said once, with its answers under it: open, over, settled, and answered', async () => {
    const two = asking([{ title: 'Which colour?', options: ['red', 'blue'] }, { title: 'Why?' }])
    for (const state of ['open', 'over', 'settled'] as const) {
      await draw(standing(two, { state }))
      expect(host.querySelector('.md-first')!.textContent).toBe('Which colour?')
      expect([times('Which colour?'), times('Why?'), times('blue')]).toEqual([1, 1, 1])
    }
    await draw(answered)
    expect(host.querySelector('.md-first')!.textContent).toBe('Which colour?')
    expect(times('Which colour?')).toBe(1)
    await click('see the choices')
    expect([times('Which colour?'), times('blue')]).toEqual([1, 1])
  })

  it('the heading is the first title that shows something, as in the list; then each field has its own, in its order', async () => {
    const card = asking([{ title: '\u200b' }, { title: 'How many?' }])
    const fields = () => [...host.querySelectorAll('[data-question]')].map(f => f.textContent)
    await draw(card)
    expect(host.querySelector('.md-first')!.textContent).toBe('How many?')
    expect(fields()).toEqual(['⟨U+200B⟩', 'How many?'])
    await type(0, 'red')
    await type(1, 'four')
    await click('Answer')
    expect(posts[0]!.text).toBe('> \u200b\n\nred\n\n> How many?\n\nfour')
    await draw(standing(card, { state: 'answered', answer: { ...answered.record!.question!.answer!, text: '> \n\nred\n\n> How many?\n\nfour' } }))
    expect(host.querySelector('.md-first')!.textContent).toBe('How many?')
    expect(host.querySelector('[data-text]')!.textContent!.replace(/\s+/g, ' ').trim()).toBe('red How many? four')
  })

  it('answered at length: not said again in its beginning nor in the whole; the other questions are, and words of another form stay', async () => {
    const title = 'Which colour?\nOne of the two.'
    const whole = '> Which colour?\n> One of the two.\n\nblue\n\n> Why?\n\nIt is calm.'
    const said = (o: Partial<Message>): Message => {
      const card = asking([{ title, options: ['red', 'blue'] }, { title: 'Why?' }])
      return { ...card, record: { ...card.record!, question: { ...card.record!.question!, answer: { ...answered.record!.question!.answer!, ...o } } } }
    }
    const body = () => host.querySelector('[data-text]')!.textContent!.replace(/\s+/g, ' ').trim()
    full.mockResolvedValue({ message: said({ text: whole, long: false }).record!.question!.answer!, names: {} })
    for (const [beginning, left] of [[whole.slice(0, 37), 'blshow all'], ['> Which colour?\n> One', 'show all']] as const) {
      opened = new Opened()
      await draw(said({ text: beginning, long: true }))
      expect(body()).toBe(left)
      await click('show all')
      await vi.waitFor(() => expect(body()).toBe('blue Why? It is calm.'))
      expect(times('Which colour?')).toBe(1)
    }
    opened = new Opened()
    for (const [own, drawn] of [['As I said: blue.', 'As I said: blue.'], ['> Which colour', 'Which colour']] as const) {
      await draw(said({ text: own }))
      expect(body(), 'a whole answer is never left out').toBe(drawn)
    }
    const thread = said({ text: whole })
    await draw({ ...thread, place: { ...thread.place, root: 'r1' } })
    expect(body()).toBe('Which colour? One of the two. blue Why? It is calm.')
  })

  it('a sign that nobody sees in the question: marked in the heading, sent as it is, and the answer as it is stored without it still begins after the question', async () => {
    const title = 'Which\u200b colour?'
    const card = asking([{ title, options: ['red', 'blue'] }])
    await draw(card)
    await pick('blue')
    await click('Answer')
    expect(posts[0]!.text).toBe(`> ${title}\n\nblue`)
    await draw({ ...card, record: { ...card.record!, question: { ...card.record!.question!, answer: { ...answered.record!.question!.answer!, text: '> Which colour?\n\nblue' } } } })
    expect(host.querySelector('.md-first')!.textContent).toBe('Which⟨U+200B⟩ colour?')
    expect(host.querySelector('[data-text]')!.textContent!.trim()).toBe('blue')
  })

  it('asked in a thread it is a reply: no heading, its question in the form', async () => {
    await draw({ ...open, place: { ...open.place, root: 'r1' } })
    expect(host.querySelector('.md-first')).toBeNull()
    expect(times('Which colour?')).toBe(1)
  })
})

/** The outbox of the card's own thread, which nobody has open here. */
const inBox = () => outboxes.of({ project: open.project, intent: (open.place.channel as { id: string }).id, root: open.id }).snapshot().map(i => i.state)
const refused = new Refused(422, { kind: 'invalid', code: 'x', message: 'no', params: {} })
/** What the service says to an answer whose question no longer waits for it. */
const past = (code: string) => new Refused(422, { kind: 'invalid', code: `inputs.question_${code}`, message: 'no', params: {} })

describe('not answered', () => {
  it('a choice sent is a message to the agent in the card’s own thread, once', async () => {
    await draw(open)
    expect(text()).toContain('Which colour?')
    const beside = () => bare(button('Answer')!.parentElement!)
    expect([button('Answer')!.disabled, beside()]).toEqual([true, 'Answer'])
    await pick('blue')
    await click('Answer')
    expect(posts).toEqual([{ to: { channel: 'intent', id: (open.place.channel as { id: string }).id, root: open.id }, recipient: `agent:${by}`, text: '> Which colour?\n\nblue', draft: open.id, files: [] }])
    // Sent, and its card not read again yet: it cannot be sent a second time.
    expect([button('Answer')!.disabled, beside()]).toEqual([true, 'Answeron its way…'])
  })

  it('in a thread, the answer goes to that thread; in a project’s channel, to that channel', async () => {
    await draw({ ...open, place: { channel: { kind: 'project', id: open.project }, root: 'r1' } })
    await pick('red')
    await click('Answer')
    expect(posts[0]!.to).toEqual({ channel: 'project', id: open.project, root: 'r1' })
  })

  it('several questions: sent once all are answered, as one message in their order; words of one’s own go with a choice, after an empty line', async () => {
    await draw(asking([{ title: 'Which colour?', options: ['red', 'blue'] }, { title: 'Which name?\nA short one.' }]))
    await pick('red')
    expect(button('Answer')!.disabled).toBe(true)
    await type(1, 'river')
    await type(0, 'green')
    await click('Answer')
    expect(posts[0]!.text).toBe('> Which colour?\n\nred\n\ngreen\n\n> Which name?\n> A short one.\n\nriver')
  })

  it('stopped, it can be answered still', async () => {
    await draw(open, 'stopped')
    await pick('red')
    expect(button('Answer')!.disabled).toBe(false)
  })

  it('refused, it says so on the card, and is sent again under the same id', async () => {
    answer = () => Promise.reject(refused)
    await draw(open)
    await pick('red')
    await click('Answer')
    expect(host.querySelector('[data-not-sent="refused"]')).not.toBeNull()
    answer = async () => 'm1'
    await click('send again')
    expect(posts.map(p => p.draft)).toEqual([open.id, open.id])
  })

  it('words that nobody sees are no answer, and nothing goes with a choice for them', async () => {
    await draw(open)
    await type(0, '\u200b \u2060')
    expect(button('Answer')!.disabled).toBe(true)
    await pick('blue')
    await click('Answer')
    expect(posts[0]!.text).toBe('> Which colour?\n\nblue')
  })

  it('a choice that shows nothing is not offered: its answer would say nothing', async () => {
    await draw(asking([{ title: 'Which colour?', options: ['red', '\u200b'] }]))
    expect([...host.querySelectorAll('label')].map(l => l.textContent)).toEqual(['red', 'None of these'])
  })

  it('"None of these", apart from the choices, takes a pick back: alone it is no answer, with words the words are; without choices it is not there', async () => {
    await draw(asking([{ title: 'Which colour?', options: ['red', 'blue'] }, { title: 'Why?' }]))
    expect([...host.querySelectorAll('label')].map(l => [l.textContent, l.hasAttribute('data-apart')])).toEqual([['red', false], ['blue', false], ['None of these', true]])
    await pick('red')
    await type(1, 'it is')
    expect(button('Answer')!.disabled).toBe(false)
    await pick('None of these')
    expect([host.querySelectorAll('input:checked').length, button('Answer')!.disabled, host.querySelector('[aria-invalid], [role=alert]')]).toEqual([1, true, null])
    await type(0, 'green')
    await click('Answer')
    expect(posts[0]!.text).toBe('> Which colour?\n\ngreen\n\n> Why?\n\nit is')
  })

  it('each group has its question’s title as its name, also where that is the heading, and each field has it too', async () => {
    await draw(asking([{ title: 'Which\u200b colour?', options: ['red', 'blue'] }, { title: 'Why?' }]))
    expect([...host.querySelectorAll('fieldset')].map(f => f.getAttribute('aria-label'))).toEqual(['Which⟨U+200B⟩ colour?', 'Why?'])
    expect([...host.querySelectorAll('input[type=text]')].map(f => f.getAttribute('aria-label'))).toEqual(['Which⟨U+200B⟩ colour? another answer', 'Why? Answer'])
  })

  it('the field says what its words will be: the answer, another answer, or a note with the choice; it is one field, and keeps them', async () => {
    await draw(asking([{ title: 'Which colour?', options: ['red', 'blue'] }, { title: 'Why?' }]))
    const fields = () => [...host.querySelectorAll<HTMLInputElement>('input[type=text]')]
    const says = () => fields().map(f => f.placeholder)
    const [first] = fields()
    expect(says()).toEqual(['another answer', 'Answer'])
    await type(0, 'the dark one')
    await pick('blue')
    expect([says(), fields()[0]!.getAttribute('aria-label')]).toEqual([['Add a note', 'Answer'], 'Which colour? Add a note'])
    await pick('None of these')
    expect([says(), fields()[0] === first, first!.value]).toEqual([['another answer', 'Answer'], true, 'the dark one'])
  })

  it('the keys answer from inside the form, once for one press, and only what "Answer" would send', async () => {
    await draw(open)
    const key = (on: Element, o: KeyboardEventInit) => act(async () => void on.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true, ...o })))
    const field = host.querySelector('input[type=text]')!
    await key(field, { metaKey: true })
    await pick('blue')
    for (const o of [{}, { metaKey: true, repeat: true }, { metaKey: true, isComposing: true }]) await key(field, o)
    expect(posts).toEqual([])
    await key(field, { ctrlKey: true })
    await key(field, { ctrlKey: true })
    expect(posts).toHaveLength(1)
  })

  it('sent by the keyboard, it stands at the answer when the form goes, never at the page’s start', async () => {
    await draw(open)
    await pick('blue')
    button('Answer')!.focus()
    await click('Answer')
    const at = () => [document.activeElement === document.body, document.activeElement!.contains(host.querySelector('[data-answered], [data-form]'))]
    expect(at()).toEqual([false, true])
    await draw(answered)
    expect(at()).toEqual([false, true])
  })
})

describe('an answer with a choice and words', () => {
  const title = 'Which colour?'
  const said = (m: Message, text: string, long = false): Message => ({ ...m, record: { ...m.record!, question: { ...m.record!.question!, answer: { ...answered.record!.question!.answer!, text, long } } } })
  const star = asking([{ title, options: ['*red*', 'blue'] }])
  const drawn = () => [...host.querySelectorAll('[data-text]')].map(e => e.textContent!.trim())

  it('the choice is drawn letter for letter, the words as Markdown under it; in a thread under the question, and of a long one what is here', async () => {
    await draw(said(star, `> ${title}\n\n*red*\n\nas *you* said`))
    expect(drawn()).toEqual(['*red*', 'as you said'])
    await draw(said({ ...star, place: { ...star.place, root: 'r1' } }, `> ${title}\n\n*red*\n\nas *you* said`))
    expect(drawn()).toEqual([title, '*red*', 'as you said'])
    await draw(said(star, `> ${title}\n\n*red*\n\nword word`, true))
    expect(drawn()).toEqual(['*red*', 'word wordshow all'])
    // Of one cut before the words nothing says that it is the choice alone.
    await draw(said(star, `> ${title}\n\nblue`, true))
    expect(drawn()).toEqual(['blueshow all'])
  })

  it('a long one in a thread stands once: the question, the choice, and the words, which alone are opened', async () => {
    const begins = `> ${title}\n\n*red*\n\nword`
    full.mockResolvedValue({ message: { text: `${begins} and *all* the rest` }, names: {} })
    await draw(said({ ...star, place: { ...star.place, root: 'r1' } }, begins, true))
    expect(drawn()).toEqual([title, '*red*', 'wordshow all'])
    await click('show all')
    expect(drawn()).toEqual([title, '*red*', 'word and all the rest'])
  })
})

describe('what is being written', () => {
  const two = asking([{ title: 'Which colour?', options: ['red', 'blue'] }, { title: 'Why?' }])
  /** The card once `text` answered it, as the list gives it (the message every receipt here names): of a long one the beginning. */
  const by = (card: Message, text: string, long = false, id = 'm1'): Message => ({ ...card, record: { ...card.record!, question: { ...card.record!.question!, answer: { ...answered.record!.question!.answer!, id, draft: card.id, text, long } } } })
  const left = () => host.querySelector('[data-left]')
  const form = () => [host.querySelector<HTMLInputElement>('input:checked')?.closest('label')!.textContent, ...[...host.querySelectorAll<HTMLInputElement>('input[type="text"]')].map(i => i.value)]

  it('is the page’s, by its card: there in another conversation, and after the way back', async () => {
    await draw(two)
    await pick('blue')
    await type(1, 'it is')
    opened = new Opened()
    await draw(two)
    expect(form()).toEqual(['blue', '', 'it is'])
    await draw({ ...two, id: 'another' })
    expect(form()).toEqual([undefined, '', ''])
  })

  it('answered from another window: it stays under that answer, each part with its question, to copy or discard; discarded it does not come back', async () => {
    await draw(two)
    await type(1, 'it is\u200b calm')
    await draw(by(two, '> Which colour?\n\nred\n\n> Why?\n\nno reason'))
    expect(left()!.querySelector('p')!.textContent).toBe('> Why?\n\nit is⟨U+200B⟩ calm')
    expect(left()!.querySelector('[data-copy], button')!.textContent).toMatch(/copy/i)
    await click('Discard')
    expect(left()).toBeNull()
    await draw(two)
    expect(form()).toEqual([undefined, '', ''])
  })

  it('sent from two windows: the words that are not the answer stay, without the one question, which the heading says', async () => {
    await draw(open)
    await pick('blue')
    await click('Answer')
    await draw(by(open, '> Which colour?\n\nred'))
    expect(left()!.querySelector('p')!.textContent).toBe('blue')
  })

  it('on its way the form is off and nothing is there to discard, also once another window answered; refused, it is', async () => {
    let no!: (e: unknown) => void
    answer = () => new Promise((_, r) => (no = r))
    const off = () => [...host.querySelectorAll('fieldset')].map(f => f.disabled)
    await draw(two)
    await pick('blue')
    await type(1, 'it is')
    expect(off()).toEqual([false, false])
    await click('Answer')
    expect(off()).toEqual([true, true])
    const theirs = by(two, '> Which colour?\n\nred\n\n> Why?\n\nno reason')
    await draw(theirs)
    expect(left()).toBeNull()
    await act(async () => no(refused))
    expect(left()!.querySelector('p')!.textContent).toBe('> Which colour?\n\nblue\n\n> Why?\n\nit is')
    expect(button('Discard')).toBeDefined()
  })

  it('sent, and not in the list yet: no words left over under the answer of another window', async () => {
    await draw(open)
    await pick('blue')
    await click('Answer')
    await draw(by(open, '> Which colour?\n\nred', false, 'm2'))
    expect([left(), inBox()]).toEqual([null, ['sent']])
  })

  it('the answer itself is not said twice; taken back, the form opens with it, to send again or change, and what was made of it meanwhile stays', async () => {
    await draw(open)
    await pick('blue')
    await click('Answer')
    await draw(by(open, '> Which colour?\n\nblue'))
    expect(left()).toBeNull()
    await draw(open)
    expect(form()).toEqual(['blue', ''])
    expect(host.querySelector('fieldset')!.disabled).toBe(false)
    await click('Answer')
    expect(posts.map(p => p.text)).toEqual(['> Which colour?\n\nblue', '> Which colour?\n\nblue'])
    await draw(by(open, '> Which colour?\n\nblue'))
    await draw(open)
    await type(0, 'green')
    await draw(by(open, '> Which colour?\n\nblue'))
    expect(left()!.querySelector('p')!.textContent).toBe('blue\n\ngreen')
  })

  it('a long answer, of which the list has the beginning: not said twice as it was sent, and what was changed past it stays', async () => {
    const long = 'word '.repeat(1000).trim()
    await draw(open)
    await type(0, long)
    await click('Answer')
    const card = by(open, `> Which colour?\n\n${long}`.slice(0, 1200), true)
    await draw(card)
    expect(left()).toBeNull()
    await draw(open)
    await type(0, `${long} more`)
    await draw(card)
    expect(left()!.querySelector('p')!.textContent).toBe(`${long} more`)
  })

  it('a long answer of another window that begins alike is not the one sent here: that stays, refused late, removed, or sent once and taken back', async () => {
    const mine = `${'word '.repeat(1000)}mine`
    const theirs = by(open, `> Which colour?\n\n${mine}`.slice(0, 1200), true, 'm2')
    const stays = () => expect(left()!.querySelector('p')!.textContent).toBe(mine)
    let no!: (e: unknown) => void
    answer = () => new Promise((_, r) => (no = r))
    await draw(open)
    await type(0, mine)
    await click('Answer')
    await draw(theirs)
    await act(async () => no(refused))
    stays()
    await click('remove')
    stays()
    await draw(open)
    answer = async () => 'm1'
    await click('Answer')
    await draw(by(open, `> Which colour?\n\n${mine}`.slice(0, 1200), true))
    expect(left()).toBeNull()
    await draw(open)
    await draw(theirs)
    stays()
  })

  it('sent again after no answer came, a long one is known by its receipt still', async () => {
    const long = 'word '.repeat(1000).trim()
    answer = () => Promise.reject(new Unreachable())
    await draw(open)
    await type(0, long)
    await click('Answer')
    answer = async () => 'm1'
    await click('send again')
    await draw(by(open, `> Which colour?\n\n${long}`.slice(0, 1200), true))
    expect([left(), inBox()]).toEqual([null, []])
  })

  it('a sign that nobody sees in it, which the service takes out, makes it no other answer', async () => {
    await draw(open)
    await type(0, 'gre\u200ben')
    await click('Answer')
    await draw(by(open, '> Which colour?\n\ngreen'))
    expect(left()).toBeNull()
  })

  it('its receipt comes after the answer is on the card: nothing is left on its way', async () => {
    let receipt!: (id: string) => void
    answer = () => new Promise(r => (receipt = r))
    await draw(open)
    await pick('blue')
    await click('Answer')
    await draw(by(open, '> Which colour?\n\nblue'))
    expect(inBox()).toEqual(['sending'])
    await act(async () => receipt('m1'))
    expect(inBox()).toEqual([])
  })

  it.each([
    ['refused', 'answered', refused, () => draw(by(open, '> Which colour?\n\nred', false, 'm2'))],
    ['refused', 'over', refused, () => draw(standing(open, { state: 'over' }))],
    ['held', 'answered', new Unreachable(), () => draw(by(open, '> Which colour?\n\nred', false, 'm2'))],
    ['held', 'settled', new Unreachable(), () => draw(standing(open, { state: 'settled' }))],
  ])('%s, then %s: it says so on the card, with what can be done; discarded, it is not sent again either', async (state, _, error, then) => {
    answer = () => Promise.reject(error)
    await draw(open)
    await pick('blue')
    await click('Answer')
    await then()
    expect(host.querySelector(`[data-not-sent="${state}"]`)).not.toBeNull()
    expect(left()!.querySelector('p')!.textContent).toBe('blue')
    await click('Discard')
    expect([left(), host.querySelector('[data-not-sent]'), inBox()]).toEqual([null, null, []])
  })

  it.each(['settled', 'over'] as const)('%s: it stays under what was asked, to copy or discard', async state => {
    await draw(open)
    await pick('blue')
    await draw(standing(open, { state }))
    expect(left()!.querySelector('p')!.textContent).toBe('blue')
    await click('Discard')
    expect(left()).toBeNull()
  })
})

describe.each([
  ['en', (who: string) => `Settled by ${who}`, 'No longer asked', 'the agent is closed', 'Answer'],
  ['zh-CN', (who: string) => `已由 ${who} 了结`, '不用回答了', 'agent 已关闭', '回答'],
  ['ja', (who: string) => `${who} が解決済みにしました`, '回答不要', 'エージェントは閉じています', '回答する'],
] as const)('no longer asked (%s)', (lang, settled, over, closed, answer) => {
  const ended = () => host.querySelector('[data-ended]')!.textContent
  const nothing = () => expect([host.querySelector('input'), button(answer)]).toEqual([null, undefined])
  beforeEach(() => act(async () => void (await i18n.changeLanguage(lang))))
  afterEach(() => act(async () => void (await i18n.changeLanguage('en'))))

  it('settled by its asker: by whom, a worker with its role; what it asked, and nothing to press', async () => {
    await draw(open)
    expect(button(answer), 'the word the next lines look for').toBeDefined()
    await draw(standing(open, { state: 'settled' }))
    expect(ended()).toBe(settled('worker-2 worker'))
    expect([times('Which colour?'), times('blue')]).toEqual([1, 1])
    nothing()
    // A closed manager is in no list of agents.
    await draw(standing(open, { state: 'settled' }), null)
    expect(ended()).toBe(settled(by.slice(0, 8)))
  })

  it('over: it says so, and that its agent is closed, if it is', async () => {
    for (const [state, said] of [['idle', over], ['unread', over], ['closed', `${over} · ${closed}`], [null, `${over} · ${closed}`]] as const) {
      await draw(standing(open, { state: 'over' }), state)
      expect(ended()).toBe(said)
      expect([times('Which colour?'), times('blue')]).toEqual([1, 1])
      nothing()
    }
  })
})

describe('opened again, its answer taken back or not arrived', () => {
  const again = (opening: number) => standing(open, { opening })
  const chosen = () => host.querySelector<HTMLInputElement>('input:checked')?.closest('label')!.textContent
  const typed = () => host.querySelector<HTMLInputElement>('input[type="text"]')!.value
  const none = { left: null, unsent: null }
  const there = () => ({ left: host.querySelector('[data-left]'), unsent: host.querySelector('[data-not-sent]') })

  it('the form has what was given, and sends it under this opening', async () => {
    await draw(open)
    await pick('blue')
    await click('Answer')
    await draw(standing(open, { state: 'answered', answer: { ...answered.record!.question!.answer!, id: 'm1', text: '> Which colour?\n\nblue' } }))
    await draw(again(2))
    expect([chosen(), button('Answer')!.disabled]).toEqual(['blue', false])
    await click('Answer')
    await draw(again(3))
    await click('Answer')
    expect(posts.map(p => p.draft)).toEqual([open.id, `${open.id}:2`, `${open.id}:3`])
  })

  /** An answer to opening 1 that is held while the card is not drawn, and hears what stands once the service is there again. */
  async function late(error: unknown, meanwhile = async () => {}) {
    answer = () => Promise.reject(new Unreachable())
    await draw(open)
    await pick('blue')
    await click('Answer')
    await meanwhile()
    await act(async () => root.render(null))
    answer = () => Promise.reject(error)
    await act(async () => outboxes.release())
    answer = async () => 'm2'
    posts.splice(0)
  }

  it('from a thread that is not open: refused for the opening that is past, its words are in the form, nothing is offered to send again, and one press is one post', async () => {
    await late(past('opening'))
    expect(inBox()).toEqual([])
    await draw(again(2))
    expect([chosen(), button('Answer')!.disabled, there()]).toEqual(['blue', false, none])
    await click('Answer')
    expect(posts.map(p => [p.draft, p.text])).toEqual([[`${open.id}:2`, '> Which colour?\n\nblue']])
  })

  it('what the user made of the words before that refusal came stays, and is what is sent', async () => {
    await late(past('opening'), async () => {
      await draw(again(2))
      // What is on its way for the opening before turns nothing off here.
      expect([chosen(), host.querySelector('fieldset')!.disabled, there()]).toEqual(['blue', false, none])
      await pick('red')
      await type(0, 'green')
    })
    await draw(again(2))
    expect([chosen(), typed()]).toEqual(['red', 'green'])
    await click('Answer')
    expect(posts.map(p => [p.draft, p.text])).toEqual([[`${open.id}:2`, '> Which colour?\n\nred\n\ngreen']])
  })

  it('discarded before that refusal came, the form stays empty', async () => {
    await late(past('opening'), async () => {
      await draw(standing(open, { state: 'settled' }))
      await click('Discard')
    })
    await draw(again(2))
    expect([chosen(), typed(), there()]).toEqual([undefined, '', none])
  })

  it.each(['answered', 'settled', 'over'] as const)('refused as it is %s: no way to send it again is left, and its words are on the card', async state => {
    answer = () => Promise.reject(past(state))
    await draw(open)
    await pick('blue')
    await click('Answer')
    expect([inBox(), there(), chosen()]).toEqual([[], none, 'blue'])
    await draw(standing(open, { state, ...(state === 'answered' && { answer: { ...answered.record!.question!.answer!, id: 'm2' } }) }))
    expect(there().unsent).toBeNull()
    expect(there().left!.querySelector('p')!.textContent).toBe('blue')
  })
})

describe('the background, under the title', () => {
  const title = 'Which colour?'
  const behind = () => host.querySelector('[data-background]')
  const settled = () => vi.waitFor(() => expect(behind()!.querySelector('[data-text]')!.textContent!.trim()).not.toBe(''))

  it('the asker’s text without the title, in every state; none where there is none', async () => {
    const card = { ...open, draft: null, text: `${title}\n\nRed sells. **Blue** is calm.` }
    for (const m of [card, standing(card, { state: 'settled' }), standing(card, { state: 'answered', answer: answered.record!.question!.answer! })]) {
      await draw(m)
      await settled()
      expect(behind()!.textContent!.trim()).toBe('Red sells. Blue is calm.')
      expect(times(title)).toBe(1)
    }
    await draw({ ...card, text: title })
    expect([behind(), times(title)]).toEqual([null, 1])
  })

  it('a long one has "show all"', async () => {
    const whole = { ...open, draft: null, text: `${title}\n\n${'word '.repeat(500)}end` }
    full.mockResolvedValue({ message: whole, names: {} })
    await draw({ ...whole, text: whole.text.slice(0, 1200), long: true })
    await settled()
    expect(behind()!.textContent).not.toContain('end')
    await click('show all')
    await vi.waitFor(() => expect(behind()!.textContent).toContain('end'))
    expect(times(title)).toBe(1)
  })

  it('Codex’s own text lists what the form has, and is not said again', async () => {
    await draw(open)
    expect(behind()).toBeNull()
    await draw({ ...asking([{ title }, { title: 'Why?' }]), text: `${title}\n\nWhy?` })
    expect([behind(), times('Why?')]).toEqual([null, 1])
  })
})

describe('when it was asked', () => {
  const at = (asked: string): Message => ({ ...open, record: { ...open.record!, question: { ...open.record!.question!, at: asked } } })
  it('says so when the card came a minute later or more, and not else', async () => {
    await draw(open)
    expect(host.querySelector('[data-asked-at]')!.textContent).toMatch(/^asked .*2026/)
    await draw(at(new Date(Date.parse(open.created_at) - 59_000).toISOString()))
    expect(host.querySelector('[data-asked-at]')).toBeNull()
  })
})

describe('answered', () => {
  it.each(['---', '***', '* a  list'])('a choice is drawn as it was in the form (%s), in the channel and in a thread; other words are Markdown', async option => {
    const card = (text: string, root: string | null = null) => {
      const m = standing(asking([{ title: 'Which line?', options: [option, 'none'] }]), { state: 'answered', answer: { ...answered.record!.question!.answer!, text } })
      return { ...m, place: { ...m.place, root } }
    }
    const given = `> Which line?\n\n${option}`
    for (const root of [null, 'r1']) {
      await draw(card(given, root))
      expect(host.querySelector('[data-choice]')!.textContent).toBe(option)
      expect([times('Which line?'), host.querySelectorAll('[data-card] :is(hr, li)').length]).toEqual([1, 0])
    }
    await draw(card(`${given} is right`))
    expect(host.querySelector('[data-choice]')).toBeNull()
    await draw(card('> Which line?\n\n**none**'))
    await vi.waitFor(() => expect(host.querySelector('[data-text] strong')!.textContent).toBe('none'))
  })

  it('an answer that came as its beginning is no choice, also when that is one letter for letter: "Show all" stays', async () => {
    const option = 'x'.repeat(1_185)
    const cut = { ...answered.record!.question!.answer!, text: `> Which line?\n\n${option}`, long: true }
    await draw(standing(asking([{ title: 'Which line?', options: [option, 'none'] }]), { state: 'answered', answer: cut }))
    expect([host.querySelector('[data-choice]'), host.querySelectorAll('[data-show-all]').length]).toEqual([null, 1])
  })

  it('the answer and what became of it; the choices on asking', async () => {
    await draw(answered)
    await vi.waitFor(() => expect(host.querySelector('[data-card] [data-text]')!.textContent!.trim()).toBe('red'))
    expect(host.querySelector('[data-answered]')!.textContent).toMatch(/^answered · You · /)
    expect(host.querySelector('[data-card] [data-state="not_delivered"]')).not.toBeNull()
    expect(button('Answer')).toBeUndefined()
    expect(text()).not.toContain('blue')
    await click('see the choices')
    expect(text()).toContain('blue')
  })
})
