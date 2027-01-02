// A model's question as a flat form (page.md 8.4; sidecar.md 5.5): each question its header,
// its text and its choices, one of them (radio buttons) or several (`multi`, check boxes), and
// "another answer" where the form allows one. "Answer" once every question is answered; each
// question's answer goes under its id (the harness's, or its position for Claude) as the texts
// chosen, the typed one last. A question by message is drawn with it too, and has a rule of its
// own (`asked`). What is written in it is the page's, by its card (opened.ts).
import { useContext, useId } from 'react'
import { useT } from '@/i18n'
import { visible } from '@/content/visible'
import { sendKeys } from '@/lib/keys'
import { Button } from '@/ui/primitives/button'
import type { Question } from '../../api/harness'
import { answerKeys } from '../../lib/keys'
import { written } from '../compose'
import { CardDraftsContext, useOpenedIn } from '../opened'
import { useChatText } from '../text'

interface Given {
  picked: string[]
  /** "None of these". */
  none?: boolean
  typed: string
}

/** `asked`: the title of a question by message, which may stand over the card and not here. Its pick and words are one answer together, and "None of these" takes a pick back. */
export type Asked = Question & { asked?: string }

/** What is written in a card's form, by the question's id. A Map: an id is the harness's text, and one named as an object's own property (`constructor`) is a question as any other. */
type Written = ReadonlyMap<string, Given>
export const NOTHING: Written = new Map()

/** What is written in the form of the card whose message is `id`. */
export const useCardDraft = (id: string) => useOpenedIn(useContext(CardDraftsContext), id, 'answers', NOTHING)

const of = (w: Written, q: Question): Given => w.get(q.id) ?? { picked: [], typed: '' }

/** What `w` answers to `q`: the texts chosen, the typed one last; to a harness's one choice, the typed one in its place. Typed words that nobody sees are none. */
export function answerOf(w: Written, q: Asked): string[] {
  const g = of(w, q)
  if (written(g.typed) === '') return g.picked
  return [...(q.multi || q.asked !== undefined ? g.picked : []), g.typed.trim()]
}

/** `busy`: its answer is on its way, and the form is off as a whole. `beside`: a word beside "Answer". */
export function QuestionForm({ id, form, busy, send, beside }: { id: string; form: { questions: Asked[] }; busy: boolean; send: (answer: Record<string, string[]>) => void; beside?: string }) {
  const { t } = useT()
  const [given, setGiven] = useCardDraft(id)
  const off = busy || !form.questions.every(q => answerOf(given, q).length > 0)
  const answer = () => { if (!off) send(Object.fromEntries(form.questions.map(q => [q.id, answerOf(given, q)]))) }
  return (
    <div className="flex flex-col gap-3" data-form="" onKeyDown={e => answerKeys(e, answer)}>
      {form.questions.map(q => (
        <One key={q.id} q={q} off={busy} g={of(given, q)} set={g => setGiven(new Map(given).set(q.id, g))} />
      ))}
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <Button size="sm" disabled={off} onClick={answer}>
          {t('choice.answer')}<kbd className="font-sans font-normal opacity-80" aria-hidden>{sendKeys()}</kbd>
        </Button>
        {beside !== undefined && <span className="text-xs text-ink-2">{beside}</span>}
      </div>
    </div>
  )
}

function One({ q, off, g, set }: { q: Asked; off: boolean; g: Given; set: (g: Given) => void }) {
  const { t } = useChatText()
  const shared = useT().t
  const name = useId()
  const title = visible(q.asked ?? (q.text || (q.header ?? '')))
  const lists = (q.options ?? []).length > 0
  // What the typed words will be.
  const words = q.asked === undefined || (lists && g.picked.length === 0) ? t('ask.other') : shared(lists ? 'choice.addNote' : 'choice.answer')
  const pick = (label: string, on: boolean) =>
    set({ picked: q.multi ? (on ? [...g.picked, label] : g.picked.filter(l => l !== label)) : on ? [label] : [], typed: g.typed })
  return (
    <fieldset className="flex flex-col gap-1 wrap-anywhere" disabled={off} aria-label={title} data-question={q.id}>
      {q.header !== undefined && <legend className="text-xs font-[600] text-ink">{visible(q.header)}</legend>}
      {q.text !== '' && <p className="text-sm whitespace-pre-wrap">{visible(q.text)}</p>}
      {(q.options ?? []).map(o => (
        <label key={o.label} className="flex items-baseline gap-2 text-sm">
          <input type={q.multi ? 'checkbox' : 'radio'} name={name} checked={g.picked.includes(o.label)} onChange={e => pick(o.label, e.target.checked)} />
          <span>
            {visible(o.label)}
            {o.description !== undefined && <span className="text-xs text-ink-2"> · {visible(o.description)}</span>}
          </span>
        </label>
      ))}
      {q.asked !== undefined && lists && (
        <label className="mt-0.5 flex items-baseline gap-2 border-t border-line pt-1.5 text-sm" data-apart="">
          <input type="radio" name={name} checked={g.none === true} onChange={() => set({ picked: [], none: true, typed: g.typed })} />
          {shared('choice.other')}
        </label>
      )}
      {q.other && (
        <input
          type="text"
          value={g.typed}
          placeholder={words}
          aria-label={`${title} ${words}`}
          onChange={e => set({ ...g, typed: e.target.value })}
          className="rounded-sm border border-input bg-transparent px-2 py-1 text-sm"
        />
      )}
    </fieldset>
  )
}
