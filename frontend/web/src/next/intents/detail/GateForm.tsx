// What the user puts in at a waiting gate (its result, a note, files), and every answer given to
// it. Of the present page's work/GateForm.tsx. Nothing is sent from here: it all goes through
// answers.ts, which the page holds.
import { useContext, useEffect, useId, useRef, useState, type ClipboardEvent, type DragEvent } from 'react'
import { Button } from '@/ui/primitives/button'
import { DraftTextarea } from '@/ui/DraftField'
import { RadioGroup, RadioGroupItem } from '@/ui/primitives/radio-group'
import { ToggleGroup, ToggleGroupItem } from '@/ui/primitives/toggle-group'
import { Chose, ChoiceSurface } from '@/content/choice/Choice'
import { needsNote, noteWords, OTHER, showsNothing } from '@/content/choice/surface'
import { visible } from '@/content/visible'
import { useT } from '@/i18n'
import { CopyButton } from '@/ui/CopyButton'
import { Icon } from '@/ui/Icon'
import { RefusalLine } from '../../app/frames'
import { local, type Local } from '../../attachments/bytes'
import { Files } from '../../attachments/Files'
import type { GateResult } from '../../api/wire'
import { clean, tooMuch } from '../../chat/compose'
import { RefsContext } from '../../chat/refs'
import { SaidLine } from '../../chat/StateLine'
import { TooMuch } from '../../chat/TooMuch'
import { asksForApproval, asksForMerge, gateResult } from '../kinds'
import { useIntentText } from '../text'
import { AnswersContext, gateMessage } from './answers'
import { DeliveryLine } from './DeliveryLine'
import { DraftText, useGateDraft, wrote, type GateDraft } from './drafts'
import { OutputLink } from './Output'
import { Prose } from './Prose'
import { Left, Room, Why } from './late'
import { agentName } from './shapes'
import type { Answer, Late, Task, Unit } from './types'

/** A form's handlers that take pasted and dropped files. */
export const takes = (add: (a: Local[]) => void) => ({
  onPaste(e: ClipboardEvent) {
    const got = filesOf(e.clipboardData.files)
    if (got.length) { e.preventDefault(); add(got) }
  },
  onDrop(e: DragEvent) {
    e.preventDefault(); e.stopPropagation()
    add(filesOf(e.dataTransfer.files))
  },
})

const filesOf = (files: FileList | null) => [...(files ?? [])].map(local)

/** A small button that picks files with the system's file chooser. */
export function AttachButton({ onAdd, disabled }: { onAdd: (a: Local[]) => void; disabled?: boolean }) {
  const { t } = useIntentText()
  const input = useRef<HTMLInputElement>(null)
  return (
    <>
      <Button type="button" variant="ghost" size="xs" className="rounded-sm" disabled={disabled} onClick={() => input.current?.click()}>
        <Icon name="attach" className="size-3.5" />{t('attach.add')}
      </Button>
      <input ref={input} type="file" multiple hidden onChange={e => { onAdd(filesOf(e.target.files)); e.target.value = '' }} />
    </>
  )
}

/**
 * A waiting gate's output: what came of it and a note, which a problem needs; files welcome. A
 * gate with options (a choice) is answered by picking one, or found a problem with; a merge gate
 * with a yes or a no, each with what follows from it and neither picked at first: a merge is not
 * agreed to by a press of "Submit" alone. `late`: why none can be sent.
 */
export function GateForm({ intent, gate, answers, late }: { intent: string; gate: Task; answers: Answer[]; late?: Late }) {
  const { t } = useIntentText()
  const shared = useT().t
  const id = useId()
  const choice = gate.input.choice
  const merge = asksForMerge(gate.its)
  const blank: GateDraft = { result: merge ? undefined : choice ? 'answered' : 'done', files: [] }
  const { sent, submit: send, discard } = useContext(AnswersContext)!
  const [draft, save, saved] = useGateDraft(gate.id)
  const current = () => saved() ?? blank
  const { result, picked, files } = draft ?? blank
  const readNote = () => current().note ?? ''
  const [noteMissing, setNoteMissing] = useState(false)
  const [over, setOver] = useState<ReturnType<typeof tooMuch>>(null)
  const update = (change: Partial<GateDraft>, render = true) => save({ ...current(), ...change }, render)
  const failed = sent[gate.id]?.delivery

  const setFiles = (next: Local[]) => { if (late) return; update({ files: next }); setOver(null) }
  const add = (a: Local[]) => { if (a.length) setFiles([...current().files, ...a]) }
  const { onPaste, onDrop } = takes(add)
  const submit = () => {
    if (late) return
    const { result, ...now } = current()
    if (!result) return
    const note = readNote()
    // Pictures alone do not say what failed.
    if (result === 'problem' && showsNothing(clean(note))) return setNoteMissing(true)
    if (choice && result === 'answered') {
      if (!now.picked) return
      if (needsNote(choice, now.picked) && showsNothing(clean(note))) return setNoteMissing(true)
    }
    const much = tooMuch(note, now.files.map(f => f.file))
    if (much) return setOver(much)
    send(gate.id, intent, { ...now, result }, answers.flatMap(a => a.id ?? []))
  }

  const pick = (v: string) => {
    if (!v) return
    update({ result: v as GateResult })
    setNoteMissing(false)
  }
  const asked = result === 'answered' ? choice : undefined
  // What the note is for: why, for an option that asks it; what to do instead, for Other.
  const words = asked && noteWords(asked, picked)
  const prompt = words ? shared(words.prompt) : t('gate.note')
  const noteBlock = (
    <>
      <DraftText read={readNote} save={note => { if (late) return; update({ note }, false); if (noteMissing) setNoteMissing(false) }}>
        {(text, onText) => <DraftTextarea
          className="field" rows={2} readOnly={late !== undefined} value={text} placeholder={prompt} aria-label={prompt}
          aria-required={result === 'problem' || words !== undefined || undefined} aria-invalid={noteMissing || undefined}
          onChange={e => onText(e.target.value)} onPaste={onPaste}
        />}
      </DraftText>
      {noteMissing && <p className="text-xs text-del" role="alert">{words ? shared(words.missing) : t(merge ? 'gate.needWhy' : asksForApproval(gate.its) ? 'gate.needChangesNote' : 'gate.needNote')}</p>}
      <div className="flex flex-wrap items-center gap-2">
        <AttachButton onAdd={add} disabled={late !== undefined} />
        <span className="text-xs text-ink-2">{t('attach.hint')}</span>
      </div>
      <Files list={files} onRemove={a => setFiles(current().files.filter(x => x.id !== a.id))} fixed={late !== undefined} />
      {over && <TooMuch over={over} />}
    </>
  )

  return (
    <form
      className="flex flex-col gap-2"
      onSubmit={e => { e.preventDefault(); submit() }}
      data-gate-form=""
      data-takes-files
      onDragOver={e => e.preventDefault()}
      onDrop={onDrop}
    >
      {/* An answer sent from here that is not recorded: said, and the form is back. */}
      {failed?.step === 'failed' && <div><DeliveryLine id={gate.id} />{failed.error !== undefined && <RefusalLine error={failed.error} />}</div>}
      {merge ? (
        <RadioGroup value={result ?? ''} onValueChange={pick} disabled={late !== undefined} aria-label={t('gate.result')}>
          {(['done', 'problem'] as const).map(r => (
            <label key={r} htmlFor={`${id}-${r}`} className="flex cursor-pointer items-start gap-2 text-sm has-disabled:cursor-default">
              <RadioGroupItem id={`${id}-${r}`} value={r} className="mt-0.5" />
              <span className="min-w-0 wrap-anywhere"><b className="font-semibold">{gateResult(t, gate.its, r)}</b> <span className="text-ink-2">{t(`gate.follows.${gate.input.merge?.dropped ? 'dropped' : r}`, { base: visible(gate.input.merge?.base ?? '') })}</span></span>
            </label>
          ))}
        </RadioGroup>
      ) : (
      <ToggleGroup type="single" variant="outline" size="sm" value={result} disabled={late !== undefined} aria-label={t('gate.result')} onValueChange={pick}>
        {/* The picked one must read as picked in both themes: its own colour, not a grey tint. */}
        <ToggleGroupItem value={choice ? 'answered' : 'done'} className="h-7 px-3 text-xs data-[state=on]:border-add data-[state=on]:bg-add-row data-[state=on]:font-semibold data-[state=on]:text-add">{gateResult(t, gate.its, choice ? 'answered' : 'done')}</ToggleGroupItem>
        <ToggleGroupItem value="problem" className="h-7 px-3 text-xs data-[state=on]:border-del data-[state=on]:bg-del-row data-[state=on]:font-semibold data-[state=on]:text-del">{gateResult(t, gate.its, 'problem')}</ToggleGroupItem>
      </ToggleGroup>
      )}
      {asked ? <ChoiceSurface choice={asked} picked={picked} disabled={late !== undefined} onPick={v => { update({ picked: v }); setNoteMissing(false) }}>{noteBlock}</ChoiceSurface> : noteBlock}
      <Room instead={late && <><Why late={late} /><Left text={readNote()} discard={() => discard(gate.id)} /></>}>
        <Button type="submit" size="sm" className="rounded-sm" disabled={late !== undefined || !result || (asked && !picked)}>{asked ? shared('choice.answer') : t('gate.submit')}</Button>
      </Room>
    </form>
  )
}

/** One answer: its result, when, its note, its files, and what became of it. */
function Given({ unit, gate, a }: { unit: Unit; gate: Task; a: Answer }) {
  const { t, when } = useIntentText()
  const { agents, names } = useContext(RefsContext)!
  // The agent that waits for it, of a gate put before its task; else the teamlead.
  const to = a.said && (agents?.get(a.said.agent)?.role === 'teamlead' ? t('gate.toLead') : t('gate.toAgent', { name: agentName(a.said.agent, { agents, names }) }))
  const message = gateMessage(a, asksForMerge(gate.its) ? gate.input.sha : undefined)
  // Before a gate waits its options can still change: such a pick is said by its id, never by the words that id has now.
  // Other is no option's: its word is the page's own, also of a gate that has no list any more.
  const choice = a.picked === OTHER ? gate.input.choice ?? { surface: {} } : a.refused === 'not_waiting' ? undefined : gate.input.choice
  return (
    <li className="flex flex-col gap-1" data-answer={a.refused ? 'not_accepted' : a.id === undefined ? 'here' : 'confirmed'}>
      <div className="text-xs text-ink-2">
        <span className={a.refused ? 'text-ink' : a.result === 'problem' ? 'font-semibold text-del' : 'font-semibold text-add'}>{gateResult(t, gate.its, a.result)}</span> · {when(Date.parse(a.at))}
        {a.refused && <> · {t(`gate.refused.${a.refused}`)}</>}
        {a.refused === 'not_waiting' && asksForMerge(gate.its) && <p className="text-ink">{t('gate.teamNotTold')}</p>}
      </div>
      {a.id !== undefined && !a.refused && gate.output.version && <div><OutputLink gate={gate.its} o={gate.output.version} /></div>}
      {a.picked !== undefined && <Chose choice={choice} value={a.picked} />}
      {a.note && <div><Prose text={a.note} /></div>}
      <Files list={a.files} />
      {a.id === undefined ? <DeliveryLine id={gate.id} message={message} />
        : !a.refused && (
          <div className="flex flex-wrap items-center gap-x-2 text-xs text-ink-2">
            {a.said && <><span>{to}</span><SaidLine m={{ id: a.id, project: unit.project, place: { channel: { kind: 'intent', id: unit.id }, root: null } }} s={a.said} quiet={false} /></>}
            <CopyButton text={a.told ?? message} label={t('deliver.copy')} />
          </div>
        )}
    </li>
  )
}

/**
 * A gate's output: every answer written, oldest first, and the form while it waits. The answer
 * given here stands in the form's place from the press until the read has it. What was being
 * written when it ended otherwise stays, to be read, copied or discarded.
 */
export function GateOutput({ unit, gate }: { unit: Unit; gate: Task }) {
  const { t } = useIntentText()
  const { sent, stop, drafts } = useContext(AnswersContext)!
  const mine = sent[gate.id]
  const step = mine?.delivery.step
  const list = gate.output.answers ?? []
  const read = mine?.delivery.step === 'recorded' && list.some(a => a.id !== undefined && a.id === (mine.delivery as { id: string }).id)
  const waits = gate.state === 'waiting'
  // Known to be over (answers.ts) before this read is: the panel draws it as it is known.
  const past = step === 'over'
  const held = mine !== undefined && step !== 'failed' && !past && !read && (waits || step === 'pending')
  const over = (gate.state === 'done' || gate.state === 'dropped') && step !== 'pending' && step !== 'sending' && !past
  useEffect(() => { if (over) stop(gate.id) }, [over, stop, gate.id])
  const late: Late | undefined = unit.abandoned ? 'intent' : over || past ? (gate.state === 'dropped' ? 'dropped' : 'done') : undefined
  const given = (all: Answer[]) => all.length > 0 && <ol className="my-2 flex flex-col gap-3 first:mt-0" data-answers="">{all.map(a => <Given key={a.id ?? 'here'} unit={unit} gate={gate} a={a} />)}</ol>
  return (
    <>
      {held && given([{ result: mine.result, picked: mine.picked, note: mine.note, files: mine.files, at: mine.at }])}
      {over && given(list)}
      {((waits && !held) || over) && (late && !wrote(drafts.get(gate.id)) ? unit.abandoned && !over && <div className="text-xs text-ink-2">{t('task.late.intent')}</div> : <GateForm intent={unit.id} gate={gate} answers={list} late={late} />)}
      {gate.state === 'todo' && <div className="text-xs text-ink-2">{t('io.notWaiting')}</div>}
      {/* Under the form: one that arrives moves nothing the user is about to press. */}
      {!over && given(list)}
    </>
  )
}
