// The user's own acts on a task or a finding beside a decision: to add to it, with files, and to
// drop a task with why. The drop is the present page's work/TaskDetail.tsx `DropTask`, on its way
// as a decision is (decisions.ts); an addition goes at once and undoes nothing.
import { useContext, useState } from 'react'
import { DraftInput, DraftTextarea } from '@/ui/DraftField'
import { Button } from '@/ui/primitives/button'
import { Icon } from '@/ui/Icon'
import { useAct } from '../../api/act'
import * as calls from '../../api/calls'
import { notRead } from '../../api/client'
import { RefusalLine } from '../../app/frames'
import type { Local } from '../../attachments/bytes'
import { Files } from '../../attachments/Files'
import { tooMuch } from '../../chat/compose'
import { TooMuch } from '../../chat/TooMuch'
import { useIntentText } from '../text'
import { DecisionsContext, refused, written } from './decisions'
import { DraftText } from './drafts'
import { AttachButton, takes } from './GateForm'

/** Adds to what a task asks, or to a finding: text, files welcome. `onAdded`: the addition's id, when the answer has it. */
export function Add({ on, id, onAdded }: { on: 'task' | 'finding'; id: string; onAdded: (note: string) => void }) {
  const { t } = useIntentText()
  const { adds } = useContext(DecisionsContext)!
  const acts = useAct()
  const now = () => adds.get(id) ?? { text: '', files: [] }
  const [open, setOpen] = useState(adds.has(id))
  const [, refresh] = useState(0)
  const [over, setOver] = useState<ReturnType<typeof tooMuch>>(null)
  const { text, files } = now()
  const label = t(on === 'task' ? 'task.add' : 'finding.add')
  if (!open) return <Button type="button" variant="ghost" size="xs" className="rounded-sm" onClick={() => setOpen(true)} data-add={on}><Icon name="plus" className="size-3" />{label}</Button>
  const setFiles = (files: Local[]) => { adds.set(id, { ...now(), files }); setOver(null); refresh(n => n + 1) }
  const { onPaste, onDrop } = takes(a => { if (a.length) setFiles([...now().files, ...a]) })
  const close = () => { adds.delete(id); setOver(null); acts.clear(); setOpen(false) }
  const submit = async () => {
    const draft = now(), files = draft.files.map(f => f.file)
    const much = tooMuch(draft.text, files)
    if (much) return setOver(much)
    const r = await acts.run(async () => {
      const said = await (on === 'task' ? calls.addToTask(id, draft.text, files) : calls.addToFinding(id, draft.text, files))
      // It is written, also when this form is gone by now.
      adds.delete(id)
      return said
    })
    if (r === null) return
    if (!notRead(r.value) && r.value.note_made) onAdded(r.value.note_made)
    setOpen(false)
  }
  return (
    <form className="flex w-full flex-col gap-1.5" onSubmit={e => { e.preventDefault(); void submit() }} data-add={on} data-takes-files onDragOver={e => e.preventDefault()} onDrop={onDrop}>
      <DraftText read={() => now().text} save={next => { adds.set(id, { ...now(), text: next }); if (!!written(next) !== !!written(text)) refresh(n => n + 1) }}>
        {(value, onText) => <DraftTextarea className="field" rows={2} autoFocus={!value} readOnly={acts.busy} value={value} aria-label={label} onChange={e => onText(e.target.value)} onPaste={onPaste} />}
      </DraftText>
      <Files list={files} onRemove={a => setFiles(now().files.filter(x => x.id !== a.id))} />
      {over && <TooMuch over={over} />}
      {acts.error !== null && (refused(acts.error) ? <RefusalLine error={acts.error} /> : <p role="alert" className="text-xs">{t('task.addLost')}</p>)}
      <div className="flex flex-wrap items-center gap-2">
        <AttachButton onAdd={a => { if (a.length) setFiles([...now().files, ...a]) }} />
        <span className="text-xs text-ink-2">{t('attach.hint')}</span>
        <Button type="submit" size="xs" className="ml-auto rounded-sm" disabled={acts.busy || !written(text)}>{t('task.addConfirm')}</Button>
        <Button type="button" variant="ghost" size="xs" className="rounded-sm" disabled={acts.busy} onClick={close}>{t('task.dropCancel')}</Button>
      </div>
    </form>
  )
}

/** Marks a task no longer needed: the reason, which it needs, then the seconds to take it back. */
export function DropTask({ task, over }: { task: string; over: boolean }) {
  const { t } = useIntentText()
  const { notes, made, drop, undo } = useContext(DecisionsContext)!
  const read = () => notes.get(task) ?? ''
  const [, refresh] = useState(0)
  const [open, setOpen] = useState(notes.has(task))
  const hasReason = !!written(read())
  const m = made[task]
  const failed = m?.step === 'failed' && (refused(m.error) ? <RefusalLine error={m.error} /> : <p role="alert" className="text-xs">{t('task.dropLost')}</p>)
  if (over) return failed ? <div className="ml-auto" data-drop="failed">{failed}</div> : null
  if (m && m.step !== 'failed')
    return (
      <div className="ml-auto flex flex-wrap items-center gap-x-1.5 text-xs" aria-live="polite" data-drop={m.step}>
        <span>{t('task.dropping')} ·</span>
        <span className="font-semibold">{t(`deliver.${m.step}`)}</span>
        {m.step === 'pending' && <Button type="button" variant="ghost" size="xs" className="rounded-sm" onClick={() => { undo(task); setOpen(true) }}>{t('deliver.undo')}</Button>}
      </div>
    )
  if (!open && !failed) return <Button type="button" variant="ghost" size="xs" className="ml-auto rounded-sm" onClick={() => setOpen(true)} data-drop=""><Icon name="dropped" className="size-3" />{t('task.drop')}</Button>
  return (
    <form className="ml-auto flex min-w-0 flex-1 flex-wrap items-center justify-end gap-2" onSubmit={e => { e.preventDefault(); if (written(read())) drop(task) }} data-drop="">
      <DraftText read={read} save={reason => { notes.set(task, reason); if (!!written(reason) !== hasReason) refresh(n => n + 1) }}>
        {(reason, onText) => <DraftInput autoFocus={!reason} aria-label={t('task.dropReason')} placeholder={t('task.dropReasonHint')} value={reason} onChange={e => onText(e.target.value)} className="h-7 min-w-48 flex-1 text-xs md:text-xs" />}
      </DraftText>
      <Button type="submit" size="xs" className="rounded-sm" disabled={!hasReason}>{t('task.dropConfirm')}</Button>
      <Button type="button" variant="ghost" size="xs" className="rounded-sm" onClick={() => { notes.delete(task); undo(task); setOpen(false) }}>{t('task.dropCancel')}</Button>
      {failed && <div className="w-full">{failed}</div>}
    </form>
  )
}
