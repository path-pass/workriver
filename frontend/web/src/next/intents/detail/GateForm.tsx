// What the user puts in at a waiting gate (its result, a note, files), and every answer given to
// it. Of the present page's work/GateForm.tsx. Nothing is sent from here: it all goes through
// answers.ts, which the page holds.
import { useContext, useEffect, useRef, useState, type ClipboardEvent, type DragEvent, type KeyboardEvent } from 'react'
import { Button } from '@/ui/primitives/button'
import { DraftTextarea } from '@/ui/DraftField'
import { Chose, ChoiceSurface, PickList } from '@/content/choice/Choice'
import { noteWords, OTHER, PROBLEM } from '@/content/choice/surface'
import { visible } from '@/content/visible'
import { useT } from '@/i18n'
import { ofInputMethod, sendKeys } from '@/lib/keys'
import { CopyButton } from '@/ui/CopyButton'
import { Icon } from '@/ui/Icon'
import { RefusalLine } from '../../app/frames'
import { local, type Local } from '../../attachments/bytes'
import { Files } from '../../attachments/Files'
import { tooMuch, written } from '../../chat/compose'
import { RefsContext } from '../../chat/refs'
import { SaidLine } from '../../chat/StateLine'
import { TooMuch } from '../../chat/TooMuch'
import { Stays } from '../../lib/Stays'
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

const BLANK: GateDraft = { files: [] }

/**
 * A waiting gate's output (page.md 5.1a): one list, nothing picked at first, a note, which some
 * picks need, and files. A gate with options (a choice) is answered by one of them, by "None of
 * these" or found a problem with; any other by one of its two results, a merge's each with what
 * follows from it. `late`: why none can be sent.
 */
export function GateForm({ intent, gate, answers, late }: { intent: string; gate: Task; answers: Answer[]; late?: Late }) {
  const { t } = useIntentText()
  const shared = useT().t
  const choice = gate.input.choice
  const merge = asksForMerge(gate.its)
  const { sent, submit: send, discard } = useContext(AnswersContext)!
  const [draft, save, saved] = useGateDraft(gate.id)
  const current = () => saved() ?? BLANK
  const readNote = () => current().note ?? ''
  const field = useRef<HTMLTextAreaElement>(null)
  // Pressed without the note it needs.
  const [missing, setMissing] = useState(false)
  const [over, setOver] = useState<ReturnType<typeof tooMuch>>(null)
  const update = (change: Partial<GateDraft>, render = true) => save({ ...current(), ...change }, render)
  const failed = sent[gate.id]?.delivery
  /** The row a draft has picked. */
  const rowOf = (d: GateDraft) => (d.result === 'problem' ? PROBLEM : d.picked ?? d.result)
  /** The words of the note that a row needs, if it needs one. */
  const needed = (row: string | undefined) => {
    if (row === PROBLEM && !choice) return { prompt: t('gate.note'), missing: t(merge ? 'gate.needWhy' : asksForApproval(gate.its) ? 'gate.needChangesNote' : 'gate.needNote') }
    const words = choice && noteWords(choice, row)
    return words && { prompt: shared(words.prompt), missing: shared(words.missing) }
  }

  const setFiles = (next: Local[]) => { if (late) return; update({ files: next }); setOver(null) }
  const add = (a: Local[]) => { if (a.length) setFiles([...current().files, ...a]) }
  const { onPaste, onDrop } = takes(add)
  const submit = () => {
    const { result, ...now } = current()
    if (late || !result) return
    // Pictures alone do not say what failed.
    if (needed(rowOf(current())) && !written(now.note)) {
      setMissing(true)
      field.current!.focus()
      return field.current!.scrollIntoView?.({ block: 'nearest' })
    }
    const much = tooMuch(readNote(), now.files.map(f => f.file))
    if (much) return setOver(much)
    send(gate.id, intent, { ...now, result }, answers.flatMap(a => a.id ?? []))
  }
  const pick = (row: string) => {
    update(row === PROBLEM ? { result: 'problem', picked: undefined } : choice ? { result: 'answered', picked: row } : { result: 'done' })
    if (!needed(row)) setMissing(false)
  }
  const write = (note: string) => {
    if (late) return
    // The form is drawn for a keystroke only where that changes what it marks.
    update({ note }, !written(note) !== !written(readNote()))
    if (missing && written(note)) setMissing(false)
  }
  const onKeyDown = (e: KeyboardEvent<HTMLFormElement>) => {
    // What a file opens into is not in the form, and its keys are not the form's.
    if (e.key !== 'Enter' || ofInputMethod(e.nativeEvent) || !e.currentTarget.contains(e.target as Node)) return
    const keys = e.metaKey || e.ctrlKey
    // Held down it is one press, and writes no empty lines into the note that press missed.
    if (keys || (e.repeat && (missing || e.target !== field.current))) e.preventDefault()
    if (keys && !e.repeat) submit()
  }

  const row = draft && rowOf(draft)
  const words = needed(row)
  const prompt = words?.prompt ?? t('gate.note')
  const picks = { picked: row, onPick: pick, disabled: late !== undefined, missing: !late && row === undefined && written(draft?.note) !== '' }
  const said = (r: 'done' | 'problem') => gateResult(t, gate.its, r)
  return (
    <form
      className="flex flex-col gap-2"
      onSubmit={e => { e.preventDefault(); submit() }}
      onKeyDown={onKeyDown}
      data-gate-form=""
      data-takes-files
      onDragOver={e => e.preventDefault()}
      onDrop={onDrop}
    >
      {/* An answer sent from here that is not recorded: said, and the form is back. */}
      {failed?.step === 'failed' && <div><DeliveryLine id={gate.id} />{failed.error !== undefined && <RefusalLine error={failed.error} />}</div>}
      {choice ? <ChoiceSurface choice={choice} own={[{ value: PROBLEM, words: said('problem'), hint: shared('choice.problemHint') }]} {...picks} /> : (
        <PickList label={t('gate.result')} {...picks} rows={(['done', 'problem'] as const).map(r => ({
          value: r === 'problem' ? PROBLEM : r,
          words: merge ? <><b className="font-semibold">{said(r)}</b> <span className="text-ink-2">{t(`gate.follows.${gate.input.merge?.dropped ? 'dropped' : r}`, { base: visible(gate.input.merge?.base ?? '') })}</span></> : said(r),
        }))} />
      )}
      <DraftText read={readNote} save={write}>
        {(text, onText) => <DraftTextarea
          ref={field} className="field scroll-mb-8" rows={2} readOnly={late !== undefined} value={text} placeholder={prompt} aria-label={prompt}
          aria-required={words !== undefined || undefined} aria-invalid={missing || undefined}
          onChange={e => onText(e.target.value)} onPaste={onPaste}
        />}
      </DraftText>
      {missing && words && <p className="text-xs text-del" role="alert">{words.missing}</p>}
      <div className="flex flex-wrap items-center gap-2">
        <AttachButton onAdd={add} disabled={late !== undefined} />
        <span className="text-xs text-ink-2">{t('attach.hint')}</span>
      </div>
      <Files list={draft?.files ?? []} onRemove={a => setFiles(current().files.filter(x => x.id !== a.id))} fixed={late !== undefined} />
      {over && <TooMuch over={over} />}
      <div className="sticky bottom-0 z-10 -mx-3 border-t border-line bg-surface px-3 py-2">
        <Room instead={late && <><Why late={late} /><Left text={readNote()} discard={() => discard(gate.id)} /></>}>
          <Button type="submit" size="sm" className="rounded-sm" disabled={late !== undefined || row === undefined}>{shared('choice.answer')}<kbd className="font-sans font-normal opacity-80" aria-hidden>{sendKeys()}</kbd></Button>
        </Room>
      </div>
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
  // "None of these" is no option's: its words are the page's own, also of a gate that has no list any more.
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
  const over = (gate.state === 'done' || gate.state === 'dropped') && step !== 'pending' && step !== 'sending'
  useEffect(() => { if (over && !past) stop(gate.id) }, [over, past, stop, gate.id])
  const late: Late | undefined = unit.abandoned ? 'intent' : over || past ? (gate.state === 'dropped' ? 'dropped' : 'done') : undefined
  const given = (all: Answer[]) => all.length > 0 && <ol className="my-2 flex flex-col gap-3 first:mt-0" data-answers="">{all.map(a => <Given key={a.id ?? 'here'} unit={unit} gate={gate} a={a} />)}</ol>
  return (
    <Stays>
      {held && given([{ result: mine.result, picked: mine.picked, note: mine.note, files: mine.files, at: mine.at }])}
      {over && given(list)}
      {((waits && !held) || over) && (late && !wrote(drafts.get(gate.id)) ? unit.abandoned && !over && <div className="text-xs text-ink-2">{t('task.late.intent')}</div> : <GateForm intent={unit.id} gate={gate} answers={list} late={late} />)}
      {gate.state === 'todo' && <div className="text-xs text-ink-2">{t('io.notWaiting')}</div>}
      {/* Under the form: one that arrives moves nothing the user is about to press. */}
      {!over && given(list)}
    </Stays>
  )
}
