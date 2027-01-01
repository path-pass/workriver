// The forms of the user's actions on the left column (page.md 10, W1 to W17): each is one
// dialog, one POST naming the exact target the user saw, and its refusal shown in place in
// the service's words from the dictionaries (section 11). An action that "asks once" says its
// one question in the dialog; the dialog is that question. It runs through the one runner
// (api/act.ts): a second submit while one is on its way sends nothing.
import { useId, type FormEvent, type ReactNode } from 'react'
import { visible } from '@/content/visible'
import { Button } from '@/ui/primitives/button'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/ui/primitives/dialog'
import { Input } from '@/ui/primitives/input'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/ui/primitives/select'
import { useAct } from '../api/act'
import type { Machine, Model, Size } from '../api/wire'
import { RefusalLine } from '../app/frames'
import { useProjectsText } from './text'

/** One dialog of an action: its fields, its one question when it asks, its refusal in place. */
export function ActDialog({
  open,
  onOpenChange,
  title,
  ask,
  submit,
  danger = false,
  onSubmit,
  children,
  disabled = false,
  invalid = null,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  title: string
  ask?: string
  submit: string
  danger?: boolean
  onSubmit: () => Promise<unknown>
  children?: ReactNode
  disabled?: boolean
  /** Why what it asks about cannot be done any more, as last read: said in place, and nothing is sent. */
  invalid?: string | null
}) {
  const { t } = useProjectsText()
  const act = useAct()
  const send = async (e: FormEvent) => {
    e.preventDefault()
    if (disabled || invalid !== null) return
    if (await act.run(onSubmit)) onOpenChange(false)
  }
  return (
    <Dialog
      open={open}
      onOpenChange={o => {
        if (!o) act.clear()
        onOpenChange(o)
      }}
    >
      <DialogContent closeLabel={t('form.close')} className="max-w-md">
        <form onSubmit={send} className="flex flex-col gap-3">
          <DialogHeader>
            <DialogTitle>{visible(title)}</DialogTitle>
            {ask && <DialogDescription className="wrap-anywhere">{visible(ask)}</DialogDescription>}
          </DialogHeader>
          {children}
          {/* Once sent, its answer says how it ended. */}
          {invalid !== null && !act.busy && (
            <p role="alert" className="text-sm" data-invalid="">
              {invalid}
            </p>
          )}
          {act.error !== null && <RefusalLine error={act.error} />}
          <DialogFooter>
            <Button type="button" variant="ghost" onClick={() => onOpenChange(false)}>
              {t('form.cancel')}
            </Button>
            <Button type="submit" variant={danger ? 'destructive' : 'default'} disabled={act.busy || disabled || invalid !== null}>
              {submit}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}

/**
 * What an edit sends: the fields of `now` that are not as in `was`, what its form opened with. One
 * left alone is not sent, so that what another wrote in it meanwhile stays.
 */
export function changed<T extends object>(was: T, now: T): Partial<T> {
  return Object.fromEntries(Object.entries(now).filter(([k, v]) => JSON.stringify(v) !== JSON.stringify(was[k as keyof T]))) as Partial<T>
}

/** A labelled text field, one line or several. */
export function Field({ label, value, onChange, lines = 1, required = false, placeholder }: { label: string; value: string; onChange: (v: string) => void; lines?: number; required?: boolean; placeholder?: string }) {
  const id = useId()
  return (
    <div className="flex flex-col gap-1">
      <label htmlFor={id} className="text-xs text-ink-2">
        {label}
      </label>
      {lines > 1 ? (
        <textarea
          id={id}
          rows={lines}
          value={value}
          required={required}
          placeholder={placeholder}
          onChange={e => onChange(e.target.value)}
          className="rounded-sm border border-input bg-transparent px-2.5 py-1.5 text-sm outline-none focus-visible:border-ring"
        />
      ) : (
        <Input id={id} value={value} required={required} placeholder={placeholder} onChange={e => onChange(e.target.value)} />
      )}
    </div>
  )
}

/** A labelled choice among values. */
export function Choice<V extends string>({
  label,
  value,
  onChange,
  options,
  placeholder,
  disabled = false,
}: {
  label: string
  value: V | ''
  onChange: (v: V) => void
  options: { value: V; label: string; disabled?: boolean }[]
  placeholder?: string
  disabled?: boolean
}) {
  const id = useId()
  return (
    <div className="flex flex-col gap-1">
      <label htmlFor={id} className="text-xs text-ink-2">
        {label}
      </label>
      <Select value={value || undefined} onValueChange={v => onChange(v as V)} disabled={disabled}>
        <SelectTrigger id={id} className="w-full">
          <SelectValue placeholder={placeholder}>{value && !options.some(o => o.value === value) ? visible(value) : undefined}</SelectValue>
        </SelectTrigger>
        <SelectContent>
          {options.map(o => (
            <SelectItem key={o.value} value={o.value} disabled={o.disabled}>
              {visible(o.label)}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    </div>
  )
}

/** The harnesses the active machines found, by name, for a harness field. */
export function harnessNames(machines: Machine[]): string[] {
  const names = new Set<string>()
  for (const m of machines) if (m.state === 'active') for (const h of m.harnesses) names.add(h.harness)
  return [...names].sort()
}

/**
 * A harness and a model: the harness one of those found, the model as typed (none: its default).
 * Another harness empties the model, whose name was the one before's; the harness of `saved`, what is
 * recorded now, brings its own back. `noModel`: what an empty model means, when not the harness's default.
 */
export function ModelField({ label, value, saved, onChange, harnesses, noModel }: { label: string; value: Model; saved?: Model; onChange: (m: Model) => void; harnesses: string[]; noModel?: string }) {
  const { t } = useProjectsText()
  return (
    <fieldset className="flex flex-col gap-2 rounded-sm border border-line p-2.5">
      <legend className="px-1 text-xs text-ink-2">{label}</legend>
      <Choice label={t('form.harness')} value={value.harness} onChange={h => onChange(h === saved?.harness ? saved : { harness: h, model: null })} options={harnesses.map(n => ({ value: n, label: n }))} placeholder={t('form.pickHarness')} />
      <Field label={t('form.model')} value={value.model ?? ''} placeholder={noModel ?? t('form.modelDefault')} onChange={m => onChange({ ...value, model: m.trim() ? m : null })} />
    </fieldset>
  )
}

const SIZES = ['S', 'M', 'L'] as const

/** The same optional size on an intent and a to-do. */
export function SizeField({ value, onChange }: { value: Size | null; onChange: (size: Size | null) => void }) {
  const { t } = useProjectsText()
  return (
    <Choice<Size | 'none'>
      label={t('todos.size')}
      value={value ?? 'none'}
      onChange={s => onChange(s === 'none' ? null : s)}
      options={[...SIZES.map(s => ({ value: s, label: s })), { value: 'none', label: t('todos.noSize') }]}
    />
  )
}
