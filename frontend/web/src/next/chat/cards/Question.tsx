// A model's question as a flat form (page.md 8.4; sidecar.md 5.5): each question its header,
// its text and its choices, one of them (radio buttons) or several (`multi`, check boxes), and
// "another answer" where the form allows one. "Send" once every question is answered; each
// question's answer goes under its id (the harness's, or its position for Claude) as the texts
// chosen, the typed one last.
import { useId } from 'react'
import { visible } from '@/content/visible'
import { Button } from '@/ui/primitives/button'
import type { Form, Question } from '../../api/harness'
import { useOpened } from '../opened'
import { useChatText } from '../text'

const NONE: ReadonlyMap<string, Given> = new Map()

interface Given {
  picked: string[]
  typed: string
}

/** `beside`: a word beside "send". */
export function QuestionForm({ id, form, busy, send, beside }: { id: string; form: Form; busy: boolean; send: (answer: Record<string, string[]>) => void; beside?: string }) {
  const { t } = useChatText()
  // By the question's id, a Map: an id is the harness's text, and one named as an object's own
  // property (`constructor`) is a question as any other. Kept by the message's id (`id`)
  // outside the row (opened.ts).
  const [given, setGiven] = useOpened<ReadonlyMap<string, Given>>(id, 'answers', NONE)
  const of = (q: Question): Given => given.get(q.id) ?? { picked: [], typed: '' }
  const answer = (q: Question) => {
    const g = of(q)
    const typed = g.typed.trim()
    // One choice: the typed answer stands for it when given.
    if (!q.multi) return typed !== '' ? [typed] : g.picked
    return typed !== '' ? [...g.picked, typed] : g.picked
  }
  const ready = form.questions.every(q => answer(q).length > 0)
  return (
    <div className="flex flex-col gap-3" data-form="">
      {form.questions.map(q => (
        <One key={q.id} q={q} g={of(q)} set={g => setGiven(new Map(given).set(q.id, g))} />
      ))}
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <Button size="sm" disabled={busy || !ready} onClick={() => send(Object.fromEntries(form.questions.map(q => [q.id, answer(q)])))}>
          {t('ask.send')}
        </Button>
        {beside !== undefined && <span className="text-xs text-ink-2">{beside}</span>}
      </div>
    </div>
  )
}

function One({ q, g, set }: { q: Question; g: Given; set: (g: Given) => void }) {
  const { t } = useChatText()
  const name = useId()
  const pick = (label: string, on: boolean) =>
    set({ ...g, picked: q.multi ? (on ? [...g.picked, label] : g.picked.filter(l => l !== label)) : on ? [label] : [] })
  return (
    <fieldset className="flex flex-col gap-1" data-question={q.id}>
      {q.header !== undefined && <legend className="text-xs font-[600] text-ink">{visible(q.header)}</legend>}
      {q.text !== '' && <p className="text-sm wrap-anywhere whitespace-pre-wrap">{visible(q.text)}</p>}
      {(q.options ?? []).map(o => (
        <label key={o.label} className="flex items-baseline gap-2 text-sm">
          <input type={q.multi ? 'checkbox' : 'radio'} name={name} checked={g.picked.includes(o.label)} onChange={e => pick(o.label, e.target.checked)} />
          <span>
            {visible(o.label)}
            {o.description !== undefined && <span className="text-xs text-ink-2"> · {visible(o.description)}</span>}
          </span>
        </label>
      ))}
      {q.other && (
        <input
          type="text"
          value={g.typed}
          placeholder={t('ask.other')}
          aria-label={t('ask.other')}
          onChange={e => set({ ...g, typed: e.target.value })}
          className="rounded-sm border border-input bg-transparent px-2 py-1 text-sm"
        />
      )}
    </fieldset>
  )
}
