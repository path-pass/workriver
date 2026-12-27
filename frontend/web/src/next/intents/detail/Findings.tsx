// A review's findings and their decisions. Copied from the present page's work/Findings.tsx and
// cut to what the new record holds.
import { useContext, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { Button } from '@/ui/primitives/button'
import { DraftInput } from '@/ui/DraftField'
import { ExternalChip } from '@/content/Chips'
import { visible } from '@/content/visible'
import type { Finding, Task, Unit } from './types'
import type { Attachment } from '../../api/wire'
import { contentLang, useT } from '@/i18n'
import { Who } from '@/agents/Mark'
import { Icon, Mark } from '@/ui/Icon'
import { Files } from '../../attachments/Files'
import { Tip } from '@/ui/Tip'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/ui/primitives/collapsible'
import { findingsOf, SEVERITIES } from './select'
import { cn } from '@/lib/utils'
import { PICKED } from '../../app/roles'
import { RefusalLine } from '../../app/frames'
import { useLedTo } from '../../app/route'
import { written } from '../../chat/compose'
import { NotHere, Refs } from '../../chat/refs'
import { useIntentText } from '../text'
import { useKept } from '../../lib/kept'
import { DECISIONS, DecisionsContext, drafted, refused, release, touched, type Decision, type Made } from './decisions'
import { Add } from './Add'
import { DraftText } from './drafts'
import { Left, Room, Why } from './late'

/** The user's decision on a finding: a note, and the buttons, the suggested one marked. Of one that was replaced: the note as it was, to copy or discard. */
function Decide({ f, at }: { f: Finding; at?: string }) {
  const { t } = useIntentText()
  const { notes, made, decide, undo } = useContext(DecisionsContext)!
  const gone = f.state === 'replaced'
  const read = () => notes.get(f.id) ?? ''
  const [, refresh] = useState(0)
  const hasNote = !!written(read())
  return (
    <div className="mt-2 flex flex-col gap-1.5" data-decide="">
      <DraftText read={read} save={note => { if (gone) return; notes.set(f.id, note); if (!!written(note) !== hasNote) refresh(n => n + 1) }}>
        {(note, onText) => <DraftInput readOnly={gone} value={note} onChange={e => onText(e.target.value)} placeholder={t('decide.note')} aria-label={t('decide.note')} className="h-7 text-xs md:text-xs" />}
      </DraftText>
      <Room className="gap-1.5" instead={gone && <><Why late="replaced" />{(hasNote || made[f.id]) && <Left text={read()} discard={() => { notes.delete(f.id); undo(f.id); refresh(n => n + 1) }} />}</>}>
      <div role="group" aria-label={t('decide.label', { id: visible(f.name) })} className="contents">
        {(['accept', 'revise', 'reject', 'defer'] as const).map(d => {
          const suggested = f.recommendation?.decision === d
          // Revise is fixing it the user's way: the note says how, so it needs one.
          const needsNote = d === 'revise' && !hasNote
          return (
            <Button key={d} type="button" size="xs" variant={suggested ? 'default' : 'outline'} className="rounded-sm" disabled={needsNote || gone} aria-describedby={needsNote ? `revise-${f.id}` : undefined} onClick={() => decide(f.id, d, at)}>
              {suggested && <Icon name="agent" className="size-3" />}
              {t(`decide.${d}`)}
              {suggested && <span className="sr-only">{t('decide.suggested')}</span>}
            </Button>
          )
        })}
      </div>
      </Room>
      {!hasNote && <p id={`revise-${f.id}`} className="text-xs text-ink-2">{t('decide.reviseNeedsNote')}</p>}
    </div>
  )
}

/**
 * Whether the read `f` has the user's decision `m`, which was made when it stood as `m.at`. One sent
 * again after a lost answer may stand there already: recorded once, its time is the first's.
 */
const shows = (f: Finding, m: Made) => m.decision !== 'drop' && f.decidedBy === 'user' && (f.decidedAt !== m.at || (f.state === DECISIONS[m.decision] && written(f.note) === m.note))

/** The user's part of a finding's details: the form, or the decision on its way in its place. `now`: as it is read now, `f` as it is drawn. */
function Yours({ f, now }: { f: Finding; now: Finding }) {
  const { t } = useIntentText()
  const { made, undo } = useContext(DecisionsContext)!
  const m = made[f.id]
  if (m && m.step !== 'failed' && m.step !== 'replaced' && (m.step !== 'recorded' || !shows(now, m)))
    return (
      <div className="mt-2 flex flex-wrap items-center gap-x-1.5 text-xs" aria-live="polite" data-decision={m.step}>
        <span>{t(`decide.${m.decision as Decision}`)} ·</span>
        <span className="font-semibold">{t(`deliver.${m.step}`)}</span>
        {m.step === 'pending' && <Button variant="ghost" size="xs" className="rounded-sm" onClick={() => undo(f.id)}>{t('deliver.undo')}</Button>}
      </div>
    )
  // The teamlead's decision stands until the user makes another: theirs overrides it.
  const over = f.decidedBy === 'agent' && ['accepted', 'revised', 'rejected', 'deferred'].includes(f.state)
  if (f.state !== 'open' && f.state !== 'replaced' && !over) return null
  return (
    <div className="mt-2">
      {m?.step === 'failed' && <div data-decision="failed">{refused(m.error) ? <RefusalLine error={m.error} /> : <p role="alert">{t('decide.lost')}</p>}</div>}
      {m?.step === 'replaced' && <p data-decision="replaced" role="status">{t(`decide.${m.decision as Decision}`)} · {t('deliver.replaced')}</p>}
      {over && <span className="text-ink-2">{t('finding.override')}</span>}
      <Decide f={f} at={now.decidedAt} />
    </div>
  )
}

/** What became of a finding that is not open: of the user's own decision, said so. */
const BY_YOU = ['accepted', 'rejected', 'deferred'] as const
const became = (f: Finding) => {
  const mine = f.decidedBy === 'user' ? BY_YOU.find(s => s === f.state) : undefined
  return mine ? (`finding.byYou.${mine}` as const) : (`finding.${f.state as Exclude<Finding['state'], 'open'>}` as const)
}

/** Who decided and when, what was decided before the user changed it, and the decision's note. */
function Decided({ f }: { f: Finding }) {
  const { t, when } = useIntentText()
  return <>{f.decidedAt && <div className="text-ink-2" data-decided="">{f.decidedBy === 'user' ? t('finding.decidedByYou') : t('finding.decidedBy', { by: visible(f.decider ?? '') })} · {when(Date.parse(f.decidedAt))}</div>}{f.state !== 'dropped' && f.decidedBefore && f.decidedBefore !== 'open' && <div className="text-ink-2">{t('finding.before', { decision: t(`finding.was.${f.decidedBefore}`) })}</div>}{f.note ? <div className="whitespace-pre-line"><span className="text-ink-2">{t('io.field', { name: t(f.state === 'dropped' ? 'finding.dropped' : 'decide.noteShort') })}</span><span lang={contentLang(f.note)}><Refs text={f.note} /></span></div> : null}</>
}

/** What was added to a finding after it was reported: who, when, what; oldest first. `came`: those held (`Added`): on a narrow panel, or `always`. */
export function FindingNotes({ f, came = [], always = false }: { f: Finding; came?: string[]; always?: boolean }) {
  const { t, when } = useIntentText()
  const held = always ? 'hidden' : 'hidden @min-[560px]/task:flex'
  if (!f.notes?.length) return null
  return (
    <ul className={cn('mt-1.5 flex flex-col gap-1 text-xs', f.notes.every(n => came.includes(n.id)) && held)} aria-label={t('finding.notes', { count: f.notes.length })}>
      {f.notes.map(n => (
        <li key={n.id} className={cn('flex items-start gap-1.5', came.includes(n.id) && held)} data-held={came.includes(n.id) || undefined}>
          {n.you ? <Icon name="you" className="mt-0.5 size-3.5" /> : <Who name={n.by} />}
          <div className="min-w-0">
            <span className="text-ink-2">{n.you ? t('finding.notedByYou') : t('finding.noted', { by: visible(n.by) })} · {when(Date.parse(n.at))}</span>
            {n.text && <span className="block whitespace-pre-line wrap-anywhere" lang={contentLang(n.text)}><Refs text={n.text} /></span>}
            <Files list={n.files ?? []} />
          </div>
        </li>
      ))}
    </ul>
  )
}

/** A field of a finding's details. */
function Field({ name, text }: { name: string; text: string }) {
  const { t } = useIntentText()
  return <div><span className="text-ink-2">{t('io.field', { name })}</span><span lang={contentLang(text)}><Refs text={text} /></span></div>
}

/**
 * One finding of the picked review: a line to scan, its details behind the chevron. `picked`: the
 * address names it; it is unfolded then. `lead`: the teamlead, who decides an open one. `gone`: it
 * was replaced, and is drawn as it was last read. `onOpen`: told when it is unfolded or folded.
 */
function FindingRow({ unit, n, f: read, gone, picked, lead, onOpen, onSelect, onPick }: { unit: Unit; n: Task; f: Finding; gone: boolean; picked: boolean; lead?: string; onOpen: (id: string, open: boolean) => void; onSelect: () => void; onPick: (id: string) => void }) {
  const f: Finding = gone ? { ...read, state: 'replaced' } : read
  const { t } = useIntentText()
  const row = useRef<HTMLDivElement>(null)
  const [open, setOpen] = useState(picked)
  const [was, setWas] = useState(picked)
  // Unfolded, its details stay as they were then: an addition or a decision that comes would move
  // the buttons under them. It waits behind a line that says so, in a place that was there. The
  // user's own decision made here is drawn at once: its form goes with it.
  const [seen, setSeen] = useState<{ f: Finding; mine?: Made }>({ f })
  const drafts = useContext(DecisionsContext)
  const mine = drafts?.made[f.id]
  useEffect(() => {
    if (!drafts) return
    if (!gone) drafts.drawn.set(n.id, (drafts.drawn.get(n.id) ?? new Map()).set(read.id, { amended: n.amended, f: read }))
    return () => release(drafts, n.id, read.id)
  })
  const sent = drafts?.adding[read.id]
  const receipt = sent?.step === 'recorded' ? sent : undefined
  const shown = !gone && receipt !== undefined && !!read.notes?.some(x => x.id === receipt.note)
  useEffect(() => { if (shown) drafts!.seen(read.id) })
  useLayoutEffect(() => { onOpen(read.id, open); return () => onOpen(read.id, false) }, [onOpen, read.id, open])
  const unfold = (to: boolean) => {
    if (to && !open) setSeen({ f, mine: seen.mine })
    setOpen(to)
  }
  if (mine?.step === 'recorded' && mine !== seen.mine && shows(f, mine)) setSeen({ f, mine })
  // So is an addition they made here, once it is read.
  const [own, setOwn] = useState<string>()
  if (own !== undefined && f.notes?.some(n => n.id === own)) {
    setOwn(undefined)
    setSeen(s => ({ ...s, f: { ...s.f, notes: f.notes } }))
  }
  const had = seen.f
  const came = (f.notes ?? []).filter(n => !had.notes?.some(x => x.id === n.id)).map(n => n.id)
  const changed = !gone && (f.decidedAt !== had.decidedAt || f.state !== had.state)
  const drawn: Finding = { ...f, notes: f.notes?.filter(n => !came.includes(n.id)), state: gone ? 'replaced' : had.state, note: had.note, decidedBy: had.decidedBy, decider: had.decider, decidedAt: had.decidedAt, decidedBefore: had.decidedBefore }
  if (picked !== was) {
    setWas(picked)
    unfold(picked)
  }
  // Led to again while it is the picked one: it may have been folded, or scrolled away from.
  const [led, setLed] = useState(0)
  useLedTo(f.id, () => { unfold(true); setLed(n => n + 1) })
  // Arriving from the work a finding caused, the finding may sit below the fold of the list.
  useEffect(() => { if (picked) row.current?.scrollIntoView({ block: 'nearest' }) }, [picked, led])
  const quiet = f.state !== 'open' && f.state !== 'accepted' && f.state !== 'revised'
  const suggest = (f: Finding) => (f.state === 'open' || f.state === 'replaced') && f.recommendation ? t('finding.suggests', { decision: t(`finding.decision.${f.recommendation.decision}`) }) : ''
  const suggests = suggest(f), suggested = suggest(drawn)
  // Its count takes room from the text, which may wrap: it too is of what is drawn.
  const added = (open ? drawn : f).notes?.length ?? 0
  return (
    <Collapsible ref={row} open={open} onOpenChange={unfold} className={cn('frow group', picked && PICKED)} data-picked={picked || undefined} data-finding={f.id}>
      <div className="flex items-start gap-1 @max-[640px]/found:flex-wrap @max-[640px]/found:gap-y-0">
        <CollapsibleTrigger className="fchev" aria-label={t('finding.details', { id: visible(f.name) })}><Icon name="chev" /></CollapsibleTrigger>
        {/* Its text beside the button, not in it: the text has links of its own. A click on it is the button's. */}
        <div className="flex min-w-0 flex-1 cursor-pointer items-baseline gap-2 rounded-sm py-1 text-left" onClick={e => { if (!(e.target as Element).closest('button, a') && !getSelection()?.toString()) onSelect() }}>
          <button type="button" className="flex-none font-mono text-xs font-semibold" aria-pressed={picked} onClick={onSelect}>{visible(f.name)}</button>
          <span className={cn('truncate group-data-[state=open]:whitespace-pre-line', quiet && 'text-ink-2', f.state === 'rejected' && 'line-through')} lang={contentLang(f.problem)} data-problem=""><Refs text={f.problem} /></span>
        </div>
        {/* What was added to it since: a small count; the additions are in its details. */}
        {added > 0 && (
          <Tip text={t('finding.notes', { count: added })}>
            <span className="flex h-7 flex-none items-center gap-0.5 text-xs text-ink-2" data-added=""><Icon name="plus" className="size-3" /><span aria-hidden>{added}</span><span className="sr-only">{t('finding.notes', { count: added })}</span></span>
          </Tip>
        )}
        {/* Half the row, or a line of its own where the list is narrow, whatever it says: what comes of a finding moves nothing. */}
        <div className="flex h-7 w-1/2 flex-none items-center gap-1 overflow-x-auto text-xs whitespace-nowrap text-ink-2 [scrollbar-width:none] @max-[640px]/found:w-full @max-[640px]/found:pl-5" data-became="">
          <ExternalChip ext={f.external} />
          {suggests && <span className="max-[700px]:hidden">{suggests} ·</span>}
          {f.state === 'open' ? !unit.yours && (lead === undefined ? <Icon name="agent" className="size-3.5" /> : <Who name={lead} />) : f.decidedBy !== 'user' && f.state !== 'scheduled' && f.state !== 'done' && !gone && (f.decider === undefined ? <Icon name="agent" className="size-3.5" /> : <Tip text={f.decider}><span role="img" tabIndex={0} aria-label={visible(f.decider)} className="inline-flex flex-none rounded-sm" data-decider=""><Icon name="agent" className="size-3.5" /></span></Tip>)}
          {(f.state === 'deferred' || f.state === 'scheduled') && <Icon name="later" className="size-3.5" />}
          {/* Revised: the note specifies the fix, and the pencil marks the decision. */}
          {f.state === 'revised' && <Mark name="pen" label={t('finding.revised')} />}
          {f.state === 'open'
            ? <span className={cn(unit.yours && 'text-you-ink')}>{t(unit.yours === 'said' ? 'finding.open' : unit.yours ? 'finding.noLead' : 'finding.leadDecides')}</span>
            : <span>{t(became(f))}</span>}
          {(f.state === 'accepted' || f.state === 'revised') && f.leadsTo.length > 0 && (
            <span role="group" aria-label={t('finding.leadsTo')} className="flex flex-none items-center gap-1">
              <span>· {t('finding.leadsTo')}</span>
              {f.leadsTo.map(id => {
                const to = unit.tasks.find(n => n.id === id)
                // Not in the list, or the list not read (yet): its id, which its panel can still be opened by.
                if (!to) return unit.read ? <NotHere key={id} id={id} /> : <button key={id} type="button" className="chip flex-none" onClick={() => onPick(id)}>{id.slice(0, 8)}</button>
                return (
                  <Tip key={id} text={visible(to.title)}>
                    <button type="button" className="chip flex-none" data-state={to.state} onClick={() => onPick(id)}>{visible(to.name)} {t(`state.${to.state}`)}</button>
                  </Tip>
                )
              })}
            </span>
          )}
        </div>
      </div>
      <CollapsibleContent className="pb-1.5 pl-6 text-xs whitespace-pre-line">
        {suggested && <Field name={suggested} text={f.recommendation!.reason} />}
        <Field name={t('io.impact')} text={f.impact} />
        <div><span className="text-ink-2">{t('io.field', { name: t('io.evidence') })}</span><span className="font-mono">{f.evidence.map(visible).join(t('io.sep'))}</span></div>
        <Files list={f.files ?? []} />
        <FindingNotes f={drawn} />
        <div className="h-5 truncate" data-came-place="">
          {(came.length > 0 || changed) && <button type="button" className="underline underline-offset-2" onClick={() => setSeen({ f, mine })} data-came="">{[came.length > 0 && t('task.came', { count: came.length }), changed && t('finding.changed')].filter(Boolean).join(' · ')}</button>}
        </div>
        <Decided f={drawn} />
        <Yours f={drawn} now={f} />
        <div className="mt-2 min-h-6">
          {/* Taken, and then no read showed it: its finding was gone. What is being written now comes first. */}
          {gone && receipt && !drafted(drafts!.adds.get(f.id)) ? <div className="flex h-6 items-center gap-2" role="status" data-added-before="">{t('finding.addedBefore')}<Left text="" discard={() => drafts!.seen(f.id)} /></div>
            : <Add on="finding" id={f.id} late={gone ? 'replaced' : undefined} onAdded={setOwn} />}
        </div>
      </CollapsibleContent>
    </Collapsible>
  )
}

/** What stands above the findings of a tests task: its delivery's note and files. */
interface Above { note?: string; whole?: string; files?: Attachment[] }
// A correction's message has its own copies of the files there were.
const sameFiles = (a: Attachment[] = [], b: Attachment[] = []) => a.length === b.length && a.every((f, i) => f.name === b[i]!.name && f.size === b[i]!.size)
const same = (a: Above, b: Above) => a.note === b.note && a.whole === b.whole && sameFiles(a.files, b.files)

/**
 * The findings of `n` to draw, and what of its output is above them. While one is unfolded, the
 * user may be about to press in it: nothing comes above it or goes from there but behind a line
 * (`came`) that shows it, as an addition to a task does (page.md 10). With none unfolded all is as
 * it is read. One that was replaced stays, wherever it was, while something of the user's is at it.
 */
export function useFindings(n: Task, picked?: string) {
  const { t } = useIntentText()
  const decisions = useContext(DecisionsContext)
  const read = findingsOf(n)
  const ids = new Set(read.map(f => f.id))
  const left = decisions ? [...decisions.drawn.get(n.id)?.values() ?? []].map(d => d.f).filter(f => !ids.has(f.id) && touched(decisions, f.id)) : []
  const rows = [...left, ...read]
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set())
  const [onOpen] = useState(() => (id: string, is: boolean) => setOpen(all => {
    if (all.has(id) === is) return all
    const next = new Set(all)
    if (is) next.add(id)
    else next.delete(id)
    return next
  }))
  const holds = open.size > 0
  const list = rows.map(f => f.id).join()
  const [opening, setOpening] = useState(list)
  if (!holds && opening !== list) setOpening(list)
  const kept = useKept(rows, f => f.id, opening)
  const now: Above = { note: n.output.note, whole: n.output.whole, files: n.output.files }
  const [above, setAbove] = useState(now)
  const tests = n.its.kind === 'tests'
  const other = !same(above, now)
  // A correction writes a long note into a message of its own, changed or not: only its beginning tells of a change here.
  const changed = above.note !== now.note || !sameFiles(above.files, now.files) || (above.whole === undefined) !== (now.whole === undefined)
  const again = () => { kept.again(); setAbove(now) }
  // Led to one that is held: that is the user's own act.
  if (picked !== undefined && kept.came.includes(picked)) again()
  // An ordinary review's note is under its findings: it moves none.
  else if (other && !(holds && tests)) setAbove(now)
  const drawn = kept.shown.map(({ row }) => ({ f: row, gone: !ids.has(row.id) }))
  const moves = kept.came.length + kept.left.length > 0
  const said = [moves && (drawn.some(r => r.gone) ? t('finding.listReplaced') : t('finding.came', { count: kept.came.length })), other && tests && t(changed ? 'finding.noteChanged' : 'finding.deliveryUpdated')].filter(Boolean)
  return {
    rows: drawn,
    above,
    onOpen,
    came: said.length > 0 && <button type="button" className="min-w-0 truncate font-normal underline underline-offset-2" onClick={again} data-came="findings">{said.join(' · ')}</button>,
  }
}

/** What a review found: grouped by severity. `none`: what is said with none to draw. */
export function Findings({ unit, n, shown: { rows, onOpen }, none, finding, lead, onPick }: { unit: Unit; n: Task; shown: Pick<ReturnType<typeof useFindings>, 'rows' | 'onOpen'>; none?: ReactNode; finding?: string; lead?: string; onPick: (task: string, finding?: string) => void }) {
  const { num } = useT()
  return (
    <>
    <div className={cn('@container/found', rows.length > 0 && '-my-1 py-1')}>
      {SEVERITIES.map(s => {
        const list = rows.filter(r => r.f.severity === s)
        return list.length > 0 && (
          <section key={s} className="fgroup">
            <h4 className="flex items-baseline gap-1.5 text-xs"><b className="font-mono">{s}</b><span className="text-ink-2">{num(list.filter(r => !r.gone).length)}</span></h4>
            {list.map(({ f, gone }) => (
              <FindingRow
                key={f.id}
                unit={unit}
                n={n}
                f={f}
                gone={gone}
                onOpen={onOpen}
                lead={lead}
                picked={f.id === finding}
                onSelect={() => onPick(n.id, f.id === finding ? undefined : f.id)}
                onPick={id => onPick(id)}
              />
            ))}
          </section>
        )
      })}
    </div>
    {rows.length === 0 && none}
    </>
  )
}
