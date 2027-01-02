// What a merge gate is decided by (page.md 5.1a): from workriver's record and the data service's
// copy of the code alone, above what the teamlead wrote. It claims only what those know: a commit is a
// link, and the commits between two are named, only where the copy lists them on the line as it is now.
import { Fragment, type ReactNode } from 'react'
import { Slot, slot } from '@/content/Chips'
import { visible } from '@/content/visible'
import { contentLang } from '@/i18n'
import { cn } from '@/lib/utils'
import type { MergeAsked, Ran } from '../../api/wire'
import { Redraw } from '../../app/Placed'
import { goToTask, goToView } from '../../app/route'
import { changes, useKept } from '../../lib/kept'
import { useProjectsText } from '../../projects/text'
import type { copyOf } from '../commits'
import { taskName } from '../graph'
import { kindName } from '../kinds'
import { inRoom } from '../LineKey'
import { useIntentText } from '../text'
import type { Unit } from './types'

/** The gate's line, its intent's number, and the line's commits where they are known to be its own (commits.ts). */
export interface Merging { line: string; intentNo: number; copy: ReturnType<typeof copyOf> }

/** `record`: the gate was dropped. Its line may have another base since, and what would be merged into what is not said. */
export function MergeFacts({ unit, sha, branch, base, repository, shows, before, line, intentNo, copy, record }: Merging & Omit<MergeAsked, 'dropped'> & { unit: Unit; sha: string; record: boolean }) {
  const { t } = useIntentText()
  const { t: merges } = useProjectsText()
  const items = copy?.items ?? []
  const [at, was] = [sha, before?.commit].map(h => items.findIndex(c => c.hash === h)) as [number, number]
  // What comes while it is open moves nothing under it: the commits wait, and each sentence has the room of the longest.
  // They belong to one comparison: another end is another list, and an end listed no more takes them away,
  // not their room, or the answer under them would move.
  const listed = at >= 0 && was > at
  const { shown, again, ...lists } = useKept(listed ? items.slice(at, was).reverse() : [], c => c.hash, before && `${before.commit}:${sha}`)
  const known = listed && shown.length > 0
  const commit = (hash: string, text = hash.slice(0, 8)) => items.some(c => c.hash === hash)
    ? <button type="button" className="text-left font-mono underline underline-offset-2" onClick={() => goToView({ kind: 'intent', project: unit.project, intent: unit.id, view: 'code', line, commit: hash })} data-commit-link="">{text}</button>
    : <span className="font-mono">{text}</span>
  const fact = (k: 'merge' | 'commit' | 'before' | 'reviewed' | 'findings', body: ReactNode) => (
    <>
      <dt className="text-ink-2">{t(`gate.fact.${k}`)}</dt>
      <dd className="min-w-0 wrap-anywhere" data-fact={k}>{body}</dd>
    </>
  )
  // By its number alone: its title is an agent's words, and has no place among the records.
  const task = (id: string, no: number) => <button type="button" className="font-mono underline underline-offset-2" onClick={() => goToTask(unit.project, { id, intent: unit.id })}>{taskName(intentNo, { no })}</button>
  const ran = (list: Ran[]) => list.map((x, k) => <Fragment key={x.task}>{k > 0 && ' · '}{kindName(t, x)} {task(x.task, x.no)}</Fragment>)
  // The tests run on the commit are no review of it.
  const tests = shows.reviews.filter(x => x.kind === 'tests'), reviews = shows.reviews.filter(x => x.kind !== 'tests')
  const f = shows.findings
  const accepted = f.accepted > 0 && t(f.unhandled > f.open ? 'gate.accepted.some' : 'gate.accepted.all', { accepted: merges('merges.findings.accepted', { count: f.accepted }), left: merges('merges.unhandled', { count: f.unhandled - f.open }) })
  const rest = (['rejected', 'deferred'] as const).map(k => f[k] > 0 && merges(`merges.findings.${k}`, { count: f[k] }))
  return (
    <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1 text-xs" data-merge-facts="">
      {!record && fact('merge', <>
        <Slot text={t('gate.into', { branch: slot(0), base: slot(1) })}>{[branch, base].map(b => <span key={b} className="font-mono">{visible(b)}</span>)}</Slot>
        <span className="text-ink-2"> ({visible(repository)})</span>
      </>)}
      {fact('commit', <>
        {commit(sha, sha)}
        <span className="grid" data-copy="">
          {inRoom({
            isHead: <span className="text-ink-2">{t('gate.isHead')}</span>,
            otherHead: <span className="text-hold-ink">{t('gate.otherHead', { commit: copy?.to ?? sha })}</span>,
            notVerified: <span className="text-hold-ink">{t('gate.notVerified')}</span>,
          }, copy ? (copy.to === sha ? 'isHead' : 'otherHead') : 'notVerified')}
        </span>
      </>)}
      {before && fact('before', <>
        <Slot text={t('gate.before', { commit: slot(0), gate: slot(1) })}>{[commit(before.commit), task(before.gate, before.no)]}</Slot>
        <div className="grid" data-since="">{inRoom({ since: t('gate.since', { count: shown.length }), unknown: t('gate.sinceUnknown') }, known ? 'since' : 'unknown')}</div>
        {shown.length > 0 && <ul className={cn('max-h-40 overflow-y-auto', !known && 'invisible')}>{shown.map(({ row: c }) => <li key={c.hash}>{commit(c.hash)} <span lang={contentLang(c.subject)}>{visible(c.subject)}</span></li>)}</ul>}
        <div><Redraw count={changes(lists)} onAct={again} /></div>
      </>)}
      {fact('reviewed', <>
        {reviews.length > 0 ? ran(reviews) : merges('merges.noReview')}
        {tests.length > 0 && <> · {ran(tests)}</>}
        {shows.reviews.length > 0 && <span className="text-ink-2"> {t('gate.ofCommit')}</span>}
      </>)}
      {fact('findings', f.open + f.accepted + f.rejected + f.deferred === 0 ? merges('merges.noFindings') : <>
        {[merges('merges.findings.open', { count: f.open }), accepted, ...rest].filter(Boolean).join(' · ')}
        <span className="text-ink-2"> {t('gate.ofLine')}</span>
      </>)}
    </dl>
  )
}
