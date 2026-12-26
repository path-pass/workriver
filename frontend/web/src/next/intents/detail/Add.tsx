// The user's own acts on a task or a finding beside a decision: to add to it, with files, and to
// drop a task with why. The drop is the present page's work/TaskDetail.tsx `DropTask`, on its way
// as a decision is (decisions.ts); an addition goes at once and undoes nothing. What is written,
// its sending and what came of it are the page's, by its target: a form closed and opened again is
// where it was. What came from elsewhere and ended the task takes no form away (page.md 10): it
// stays as it is, with why it cannot be sent, to be read, copied or discarded.
import { useContext, useEffect, useState, type ReactNode } from 'react'
import { DraftInput, DraftTextarea } from '@/ui/DraftField'
import { Button } from '@/ui/primitives/button'
import { CopyButton } from '@/ui/CopyButton'
import { Icon } from '@/ui/Icon'
import { RefusalLine } from '../../app/frames'
import type { Local } from '../../attachments/bytes'
import { Files } from '../../attachments/Files'
import { tooMuch } from '../../chat/compose'
import { TooMuch } from '../../chat/TooMuch'
import { useIntentText } from '../text'
import { DecisionsContext, refused, written } from './decisions'
import { DraftText } from './drafts'
import { AttachButton, takes } from './GateForm'
import type { Late } from './types'

/** Why it cannot be sent, in room that was there: cut where it is narrow, whole on hover. */
function Why({ late }: { late: Late }) {
  const { t } = useIntentText()
  const why = t('task.cannotSend', { why: t(`task.late.${late}`) })
  return <span className="min-w-0 flex-1 truncate text-xs text-ink-2" title={why} role="status" data-late={late}>{why}</span>
}

/** What is left to do with a text that cannot be sent. */
function Left({ text, discard }: { text: string; discard: () => void }) {
  const { t } = useIntentText()
  return (
    <span className="ml-auto flex flex-none items-center gap-2">
      <CopyButton text={text} label={t('task.copyText')} />
      <Button type="button" variant="ghost" size="xs" className="rounded-sm" onClick={discard}>{t('task.discard')}</Button>
    </span>
  )
}

/** Adds to what a task asks, or to a finding: text, files or both. `late`: why it takes no more. `onAdded`: the addition's id, when the answer has it. */
export function Add({ on, id, late, onAdded }: { on: 'task' | 'finding'; id: string; late?: Late; onAdded: (note: string) => void }) {
  const { t } = useIntentText()
  const { adds, adding, add, discard } = useContext(DecisionsContext)!
  const now = () => adds.get(id) ?? { text: '', files: [] }
  const sent = adding[id]
  const busy = sent?.step === 'sending', locked = busy || late !== undefined
  const [open, setOpen] = useState(adds.has(id))
  const [, refresh] = useState(0)
  const [over, setOver] = useState<ReturnType<typeof tooMuch>>(null)
  // Recorded: said to who draws it, also by a form opened while it was on its way; that form closes, not one with another text in it.
  const [told, setTold] = useState(sent)
  useEffect(() => {
    if (sent === told) return
    setTold(sent)
    if (sent?.step !== 'recorded') return
    if (sent.note) onAdded(sent.note)
    if (!adds.has(id)) setOpen(false)
  }, [sent, told, onAdded, adds, id])
  const { text, files } = now()
  const label = t(on === 'task' ? 'task.add' : 'finding.add')
  if (!open) return late ? null : <Button type="button" variant="ghost" size="xs" className="rounded-sm" onClick={() => setOpen(true)} data-add={on}><Icon name="plus" className="size-3" />{label}</Button>
  const setFiles = (files: Local[]) => { if (locked) return; adds.set(id, { ...now(), files }); setOver(null); refresh(n => n + 1) }
  const more = (a: Local[]) => { if (a.length) setFiles([...now().files, ...a]) }
  const { onPaste, onDrop } = takes(more)
  const close = () => { discard(id); setOver(null); setOpen(false) }
  const some = !!written(text) || files.length > 0
  const submit = () => {
    if (locked || !some) return
    const much = tooMuch(now().text, now().files.map(f => f.file))
    if (much) setOver(much)
    else add(on, id)
  }
  return (
    <form className="flex w-full flex-col gap-1.5" onSubmit={e => { e.preventDefault(); submit() }} data-add={on} data-takes-files onDragOver={e => e.preventDefault()} onDrop={onDrop}>
      <DraftText read={() => now().text} save={next => { if (locked) return; adds.set(id, { ...now(), text: next }); if (!!written(next) !== !!written(text)) refresh(n => n + 1) }}>
        {(value, onText) => <DraftTextarea className="field" rows={2} autoFocus={!value} readOnly={locked} value={value} aria-label={label} onChange={e => onText(e.target.value)} onPaste={onPaste} />}
      </DraftText>
      <Files list={files} onRemove={locked ? undefined : a => setFiles(now().files.filter(x => x.id !== a.id))} />
      {over && <TooMuch over={over} />}
      {sent?.step === 'failed' && (refused(sent.error) ? <RefusalLine error={sent.error} /> : <p role="alert" className="text-xs">{t('task.addLost')}</p>)}
      <div className="flex min-h-7 flex-wrap items-center gap-2">
        {late && !busy ? <><Why late={late} /><Left text={text} discard={close} /></> : <>
          <AttachButton onAdd={more} disabled={locked} />
          <span className="text-xs text-ink-2">{t('attach.hint')}</span>
          <Button type="submit" size="xs" className="ml-auto rounded-sm" disabled={locked || !some}>{t('task.addConfirm')}</Button>
          <Button type="button" variant="ghost" size="xs" className="rounded-sm" disabled={locked} onClick={close}>{t('task.dropCancel')}</Button>
        </>}
      </div>
    </form>
  )
}

/** Marks a task no longer needed: the reason, which it needs, then the seconds to take it back. `late`: why it cannot be; `said`: what became of the task, in this place. */
export function DropTask({ task, late, said }: { task: string; late?: Late; said?: ReactNode }) {
  const { t } = useIntentText()
  const { notes, made, drop, undo } = useContext(DecisionsContext)!
  const read = () => notes.get(task) ?? ''
  const [, refresh] = useState(0)
  const [open, setOpen] = useState(notes.has(task))
  const hasReason = !!written(read())
  const m = made[task]
  // Not sent once it is too late: the reason is there again.
  const back = late !== undefined && m?.step === 'pending'
  useEffect(() => { if (back) { undo(task); setOpen(true) } }, [back, undo, task])
  const failed = m?.step === 'failed' && (refused(m.error) ? <RefusalLine error={m.error} /> : <p role="alert" className="text-xs">{t('task.dropLost')}</p>)
  // As high as the button it comes in place of: what is written over it stays where it is.
  const status = said && <div className="flex h-6 min-w-0 flex-1 items-center px-1" role="status">{said}</div>
  if (m && m.step !== 'failed' && !(late && m.step === 'recorded'))
    return (
      <div className="ml-auto flex flex-wrap items-center gap-x-1.5 text-xs" aria-live="polite" data-drop={m.step}>
        <span>{t('task.dropping')} ·</span>
        <span className="font-semibold">{t(`deliver.${m.step}`)}</span>
        {m.step === 'pending' && <Button type="button" variant="ghost" size="xs" className="rounded-sm" onClick={() => { undo(task); setOpen(true) }}>{t('deliver.undo')}</Button>}
      </div>
    )
  if (late && (m?.step === 'recorded' || (!open && !failed))) return status || <div className="h-6 flex-1" />
  if (!open && !failed) return <Button type="button" variant="ghost" size="xs" className="ml-auto rounded-sm" onClick={() => setOpen(true)} data-drop=""><Icon name="dropped" className="size-3" />{t('task.drop')}</Button>
  const close = () => { notes.delete(task); undo(task); setOpen(false) }
  return (
    <form className="ml-auto flex min-w-0 flex-1 flex-wrap items-center justify-end gap-2" onSubmit={e => { e.preventDefault(); if (!late && written(read())) drop(task) }} data-drop="">
      <DraftText read={read} save={reason => { if (late) return; notes.set(task, reason); if (!!written(reason) !== hasReason) refresh(n => n + 1) }}>
        {(reason, onText) => <DraftInput autoFocus={!reason} readOnly={late !== undefined} aria-label={t('task.dropReason')} placeholder={t('task.dropReasonHint')} value={reason} onChange={e => onText(e.target.value)} className="h-7 min-w-48 flex-1 text-xs md:text-xs" />}
      </DraftText>
      {late ? <>{status || <Why late={late} />}<Left text={read()} discard={close} /></> : <>
        <Button type="submit" size="xs" className="rounded-sm" disabled={!hasReason}>{t('task.dropConfirm')}</Button>
        <Button type="button" variant="ghost" size="xs" className="rounded-sm" onClick={close}>{t('task.dropCancel')}</Button>
      </>}
      {failed && <div className="w-full">{failed}</div>}
    </form>
  )
}
