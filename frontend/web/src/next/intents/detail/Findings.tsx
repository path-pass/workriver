// A review's findings and their decisions. Copied from the present page's work/Findings.tsx and
// cut to what the new record holds.
import { useEffect, useRef, useState } from 'react'
import { visible } from '@/content/visible'
import type { Finding, Task, Unit } from './types'
import { contentLang, useT } from '@/i18n'
import { Who } from '@/agents/Mark'
import { Icon } from '@/ui/Icon'
import { Tip } from '@/ui/Tip'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/ui/primitives/collapsible'
import { findingsOf, SEVERITIES } from './select'
import { cn } from '@/lib/utils'
import { PICKED } from '../../app/roles'
import { Refs } from '../../chat/refs'
import { useIntentText } from '../text'

/** The decision's note, when present. */
function Decided({ f }: { f: Finding }) {
  const { t } = useIntentText()
  return f.note ? <div className="whitespace-pre-line"><span className="text-ink-2">{t('io.field', { name: t('decide.noteShort') })}</span><span lang={contentLang(f.note)}><Refs text={f.note} /></span></div> : null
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
  // Arriving from the work a finding caused, the finding may sit below the fold of the list.
  useEffect(() => { if (picked) row.current?.scrollIntoView({ block: 'nearest' }) }, [picked])
  const quiet = f.state !== 'open' && f.state !== 'accepted'
  return (
    <Collapsible ref={row} open={open} onOpenChange={setOpen} className={cn('frow group', picked && PICKED)} data-picked={picked || undefined} data-finding={f.id}>
      <div className="flex items-start gap-1 @max-[480px]/found:flex-wrap @max-[480px]/found:gap-y-0">
        <CollapsibleTrigger className="fchev" aria-label={t('finding.details', { id: visible(f.name) })}><Icon name="chev" /></CollapsibleTrigger>
        {/* Its text beside the button, not in it: the text has links of its own. A click on it is the button's. */}
        <div className="flex min-w-0 flex-1 cursor-pointer items-baseline gap-2 rounded-sm py-1 text-left" onClick={e => { if (!(e.target as Element).closest('button, a') && !getSelection()?.toString()) onSelect() }}>
          <button type="button" className="flex-none font-mono text-xs font-semibold" aria-pressed={picked} onClick={onSelect}>{visible(f.name)}</button>
          <span className={cn('truncate group-data-[state=open]:whitespace-pre-line', quiet && 'text-ink-2', f.state === 'rejected' && 'line-through')} lang={contentLang(f.problem)} data-problem=""><Refs text={f.problem} /></span>
        </div>
        {/* On a line of its own where the list is narrow, whatever it says: what comes of a finding moves nothing. */}
        <div className="flex h-7 max-w-[65%] flex-none items-center gap-1 overflow-x-auto text-xs whitespace-nowrap text-ink-2 [scrollbar-width:none] @max-[480px]/found:max-w-full @max-[480px]/found:basis-full @max-[480px]/found:pl-5" data-became="">
          {f.state === 'open' ? (lead === undefined ? <Icon name="agent" className="size-3.5" /> : <Who name={lead} />) : <Icon name="agent" className="size-3.5" />}
          {f.state === 'deferred' && <Icon name="later" className="size-3.5" />}
          <span>{t(`finding.${f.state}`)}</span>
          {f.state === 'accepted' && f.leadsTo.length > 0 && (
            <span role="group" aria-label={t('finding.leadsTo')} className="flex flex-none items-center gap-1">
              <span>· {t('finding.leadsTo')}</span>
              {f.leadsTo.map(id => {
                const to = unit.tasks.find(n => n.id === id)
                return to && (
                  <Tip key={id} text={visible(to.title)}>
                    <button type="button" className="chip flex-none" data-state={to.state} onClick={() => onPick(id)}>{visible(to.name)} {t(`state.${to.state}`)}</button>
                  </Tip>
                )
              })}
            </span>
          )}
        </div>
      </div>
      <CollapsibleContent className="pb-1.5 pl-6 text-xs whitespace-pre-line"><Decided f={f} /></CollapsibleContent>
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
