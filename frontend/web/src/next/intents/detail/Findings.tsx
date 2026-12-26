// A review's findings and their decisions. Copied from the present page's work/Findings.tsx and
// cut to what the new record holds.
import { useEffect, useRef, useState } from 'react'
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
import { useLedTo } from '../../app/route'
import { NotHere, Refs } from '../../chat/refs'
import { useIntentText } from '../text'

/** The decision's note, when present. */
function Decided({ f }: { f: Finding }) {
  const { t } = useIntentText()
  return f.note ? <div className="whitespace-pre-line"><span className="text-ink-2">{t('io.field', { name: t('decide.noteShort') })}</span><span lang={contentLang(f.note)}><Refs text={f.note} /></span></div> : null
}

/** What was added to a finding after it was reported: who, when, what; oldest first. `came`: those held on a narrow panel (`Added`). */
export function FindingNotes({ f, id = false, came = [] }: { f: Finding; id?: boolean; came?: string[] }) {
  const { t, when } = useIntentText()
  if (!f.notes?.length) return null
  return (
    <ul className={cn('mt-1.5 flex flex-col gap-1 text-xs', f.notes.every(n => came.includes(n.id)) && 'hidden @min-[560px]/task:flex')} aria-label={t('finding.notes', { count: f.notes.length })}>
      {f.notes.map(n => (
        <li key={n.id} className={cn('flex items-start gap-1.5', came.includes(n.id) && 'hidden @min-[560px]/task:flex')} data-held={came.includes(n.id) || undefined}>
          <Who name={n.by} />
          <div className="min-w-0">
            <span className="text-ink-2">{id && <span className="font-mono font-semibold">{visible(f.name)} </span>}{t('finding.noted', { by: visible(n.by) })} · {when(Date.parse(n.at))}</span>
            <span className="block whitespace-pre-line wrap-anywhere" lang={contentLang(n.text)}><Refs text={n.text} /></span>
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
  if (picked !== was) {
    setWas(picked)
    setOpen(picked)
  }
  // Led to again while it is the picked one: it may have been folded, or scrolled away from.
  const [led, setLed] = useState(0)
  useLedTo(f.id, () => { setOpen(true); setLed(n => n + 1) })
  // Arriving from the work a finding caused, the finding may sit below the fold of the list.
  useEffect(() => { if (picked) row.current?.scrollIntoView({ block: 'nearest' }) }, [picked, led])
  const quiet = f.state !== 'open' && f.state !== 'accepted' && f.state !== 'revised'
  const suggests = f.state === 'open' && f.recommendation ? t('finding.suggests', { decision: t(`finding.decision.${f.recommendation.decision}`) }) : ''
  const added = f.notes?.length ?? 0
  return (
    <Collapsible ref={row} open={open} onOpenChange={setOpen} className={cn('frow group', picked && PICKED)} data-picked={picked || undefined} data-finding={f.id}>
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
          {f.state === 'open' ? (lead === undefined ? <Icon name="agent" className="size-3.5" /> : <Who name={lead} />) : <Icon name="agent" className="size-3.5" />}
          {f.state === 'deferred' && <Icon name="later" className="size-3.5" />}
          {/* Revised: the note specifies the fix, and the pencil marks the decision. */}
          {f.state === 'revised' && <Mark name="pen" label={t('finding.revised')} />}
          <span>{t(`finding.${f.state}`)}</span>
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
        {suggests && <Field name={suggests} text={f.recommendation!.reason} />}
        <Field name={t('io.impact')} text={f.impact} />
        <div><span className="text-ink-2">{t('io.field', { name: t('io.evidence') })}</span><span className="font-mono">{f.evidence.map(visible).join(t('io.sep'))}</span></div>
        <Files list={f.files ?? []} />
        <FindingNotes f={f} />
        <Decided f={f} />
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
