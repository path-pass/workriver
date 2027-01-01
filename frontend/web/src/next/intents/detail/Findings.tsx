// A review's findings and their decisions. Copied from the present page's work/Findings.tsx and
// cut to what the new record holds.
import { useContext, useEffect, useRef, useState } from 'react'
import { Button } from '@/ui/primitives/button'
import { DraftInput } from '@/ui/DraftField'
import { ExternalChip } from '@/content/Chips'
import { visible } from '@/content/visible'
import type { Finding, Task, Unit } from './types'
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
import { DECISIONS, DecisionsContext, refused, type Decision, type Made } from './decisions'
import { Add } from './Add'
import { DraftText } from './drafts'

/** The user's decision on a finding: a note, and the buttons, the suggested one marked. */
function Decide({ f, at }: { f: Finding; at?: string }) {
  const { t } = useIntentText()
  const { notes, decide } = useContext(DecisionsContext)!
  const read = () => notes.get(f.id) ?? ''
  const [, refresh] = useState(0)
  const hasNote = !!written(read())
  return (
    <div className="mt-2 flex flex-col gap-1.5" data-decide="">
      <DraftText read={read} save={note => { notes.set(f.id, note); if (!!written(note) !== hasNote) refresh(n => n + 1) }}>
        {(note, onText) => <DraftInput value={note} onChange={e => onText(e.target.value)} placeholder={t('decide.note')} aria-label={t('decide.note')} className="h-7 text-xs md:text-xs" />}
      </DraftText>
      <div role="group" aria-label={t('decide.label', { id: visible(f.name) })} className="flex flex-wrap gap-1.5">
        {(['accept', 'revise', 'reject', 'defer'] as const).map(d => {
          const suggested = f.recommendation?.decision === d
          // Revise is fixing it the user's way: the note says how, so it needs one.
          const needsNote = d === 'revise' && !hasNote
          return (
            <Button key={d} type="button" size="xs" variant={suggested ? 'default' : 'outline'} className="rounded-sm" disabled={needsNote} aria-describedby={needsNote ? `revise-${f.id}` : undefined} onClick={() => decide(f.id, d, at)}>
              {suggested && <Icon name="agent" className="size-3" />}
              {t(`decide.${d}`)}
              {suggested && <span className="sr-only">{t('decide.suggested')}</span>}
            </Button>
          )
        })}
      </div>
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
  if (m && m.step !== 'failed' && (m.step !== 'recorded' || !shows(now, m)))
    return (
      <div className="mt-2 flex flex-wrap items-center gap-x-1.5 text-xs" aria-live="polite" data-decision={m.step}>
        <span>{t(`decide.${m.decision as Decision}`)} ·</span>
        <span className="font-semibold">{t(`deliver.${m.step}`)}</span>
        {m.step === 'pending' && <Button variant="ghost" size="xs" className="rounded-sm" onClick={() => undo(f.id)}>{t('deliver.undo')}</Button>}
      </div>
    )
  // The teamlead's decision stands until the user makes another: theirs overrides it.
  const over = f.decidedBy === 'agent' && ['accepted', 'revised', 'rejected', 'deferred'].includes(f.state)
  if (f.state !== 'open' && !over) return null
  return (
    <div className="mt-2">
      {m?.step === 'failed' && <div data-decision="failed">{refused(m.error) ? <RefusalLine error={m.error} /> : <p role="alert">{t('decide.lost')}</p>}</div>}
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
 * address names it; it is unfolded then. `lead`: the teamlead, who decides an open one.
 */
function FindingRow({ unit, f, picked, lead, onSelect, onPick }: { unit: Unit; f: Finding; picked: boolean; lead?: string; onSelect: () => void; onPick: (id: string) => void }) {
  const { t } = useIntentText()
  const row = useRef<HTMLDivElement>(null)
  const [open, setOpen] = useState(picked)
  const [was, setWas] = useState(picked)
  // Unfolded, its details stay as they were then: an addition or a decision that comes would move
  // the buttons under them. It waits behind a line that says so, in a place that was there. The
  // user's own decision made here is drawn at once: its form goes with it.
  const [seen, setSeen] = useState<{ f: Finding; mine?: Made }>({ f })
  const mine = useContext(DecisionsContext)?.made[f.id]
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
  const changed = f.decidedAt !== had.decidedAt || f.state !== had.state
  const drawn: Finding = { ...f, notes: f.notes?.filter(n => !came.includes(n.id)), state: had.state, note: had.note, decidedBy: had.decidedBy, decider: had.decider, decidedAt: had.decidedAt, decidedBefore: had.decidedBefore }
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
  const suggest = (f: Finding) => f.state === 'open' && f.recommendation ? t('finding.suggests', { decision: t(`finding.decision.${f.recommendation.decision}`) }) : ''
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
          {f.state === 'open' ? !unit.yours && (lead === undefined ? <Icon name="agent" className="size-3.5" /> : <Who name={lead} />) : f.decidedBy !== 'user' && f.state !== 'scheduled' && f.state !== 'done' && (f.decider === undefined ? <Icon name="agent" className="size-3.5" /> : <Tip text={f.decider}><span role="img" tabIndex={0} aria-label={visible(f.decider)} className="inline-flex flex-none rounded-sm" data-decider=""><Icon name="agent" className="size-3.5" /></span></Tip>)}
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
        <div className="mt-2"><Add on="finding" id={f.id} onAdded={setOwn} /></div>
      </CollapsibleContent>
    </Collapsible>
  )
}

/** What a review found: grouped by severity. */
export function Findings({ unit, n, finding, lead, onPick }: { unit: Unit; n: Task; finding?: string; lead?: string; onPick: (task: string, finding?: string) => void }) {
  const { num } = useT()
  const found = findingsOf(n)
  return (
    <div className="@container/found -my-1 py-1">
      {SEVERITIES.map(s => {
        const list = found.filter(f => f.severity === s)
        return list.length > 0 && (
          <section key={s} className="fgroup">
            <h4 className="flex items-baseline gap-1.5 text-xs"><b className="font-mono">{s}</b><span className="text-ink-2">{num(list.length)}</span></h4>
            {list.map(f => (
              <FindingRow
                key={f.id}
                unit={unit}
                f={f}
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
  )
}
