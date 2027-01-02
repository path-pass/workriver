// The one list of a gate (page.md 5.1a): radio buttons, one result or option each. For a question
// its options (surface.ts), the subset's ChoicePicker, then the page's own rows, apart by a line:
// "None of these", and what the form adds ("Problem"). Nothing else is drawn, whatever the surface
// holds. The form around it (next/intents/detail/GateForm.tsx) holds the note under it and the
// action that sends the pick. A2UI's own renderer would replace the rows of the surface
// (docs/design/ui/content.md, Options).
import { useId, type ReactNode } from 'react'
import { RadioGroup, RadioGroupItem } from '@/ui/primitives/radio-group'
import { contentLang, useT } from '@/i18n'
import { isOther, labelOf, needsNote, optionsOf, OTHER, type Choice } from './surface'
import { Content, Slot, SLOT } from '@/content/Chips'

/** A row: the value it picks, its words, and in a few words what it asks of the note. */
export interface Row { value: string; words: ReactNode; lang?: string; hint?: string }

interface Picks {
  /** The value picked, if any. */
  picked?: string
  onPick?: (value: string) => void
  /** Shown, not to be changed. */
  disabled?: boolean
  /** A pick is what is missing: each row is marked. */
  missing?: boolean
}

/** The list. `own`: the page's rows, after the asker's and apart from them: an option may have the same words. */
export function PickList({ rows, own = [], label, picked, onPick, disabled, missing }: Picks & { rows: Row[]; own?: Row[]; label: string }) {
  const id = useId()
  return (
    <RadioGroup value={picked ?? ''} onValueChange={onPick} disabled={disabled} aria-label={label}>
      {[...rows, ...own].map((r, k) => (
        <label key={r.value} htmlFor={`${id}-${k}`} className="flex cursor-pointer items-start gap-2 text-sm has-disabled:cursor-default data-apart:border-t data-apart:border-line data-apart:pt-2" data-apart={k > 0 && k === rows.length ? '' : undefined}>
          <RadioGroupItem id={`${id}-${k}`} value={r.value} className="mt-0.5" aria-invalid={missing || undefined} />
          <span className="min-w-0 wrap-anywhere" lang={r.lang}>{r.words}</span>
          {r.hint !== undefined && <span className="flex-none text-xs/5 text-ink-2">{r.hint}</span>}
        </label>
      ))}
    </RadioGroup>
  )
}

/** The options of `choice` and "None of these", then the rows of the form's own. */
export function ChoiceSurface({ choice, own = [], ...picks }: Picks & { choice: Choice; own?: Row[] }) {
  const { t } = useT()
  const options = optionsOf(choice)
  // Nothing to draw: no "None of these" either.
  const other = options.length > 0 && isOther(choice, OTHER) ? [{ value: OTHER, words: t('choice.other'), hint: t('choice.otherHint') }] : []
  return <PickList {...picks} label={t('choice.pick')} own={[...other, ...own]} rows={options.map(o => ({ value: o.value, words: o.label, lang: contentLang(o.label), hint: needsNote(choice, o.value) ? t('choice.withNote') : undefined }))} />
}

/** What the user picked, by its words ("None of these" in the page's; the value when the options no longer name it). */
export function Chose({ choice, value }: { choice?: Choice; value: string }) {
  const { t } = useT()
  const label = (choice && labelOf(choice, value)) ?? (choice && isOther(choice, value) ? t('choice.other') : value)
  return <p className="text-sm text-ink-2"><Slot text={t('choice.chose', { label: SLOT })}><span className="text-ink"><Content text={label} /></span></Slot></p>
}
