// What a merge gate is decided by (merge-consent.md 5): from workriver's record and the data service's
// copy of the code alone, above what the teamlead wrote. It claims only what those know: a commit is a
// link, and the commits between two are named, only where the copy lists them on the line as it is now.
import { Fragment, type ReactNode } from 'react'
import { Slot, slot } from '@/content/Chips'
import { visible } from '@/content/visible'
import { contentLang } from '@/i18n'
import type { Line, MergeAsked, Ran } from '../../api/wire'
import { Redraw } from '../../app/Placed'
import { go } from '../../app/route'
import { changes, useKept } from '../../lib/kept'
import { useProjectsText } from '../../projects/text'
import type { copyOf } from '../commits'
import { kindName } from '../kinds'
import { inRoom } from '../LineKey'
import { useIntentText } from '../text'
import type { Unit } from './types'

/** The gate's line, its repository's name once read, and its commits where they are known to be its own (commits.ts). */
export interface Merging { line: Line; repository?: string; copy: ReturnType<typeof copyOf> }

export function MergeFacts({ unit, sha, shows, before, line, repository, copy, chip }: Merging & MergeAsked & { unit: Unit; sha: string; chip: (task: string) => ReactNode }) {
  const { t } = useIntentText()
  const { t: merges } = useProjectsText()
  const items = copy?.items ?? []
  const [at, was] = [sha, before?.commit].map(h => items.findIndex(c => c.hash === h)) as [number, number]
  // What comes while it is open moves nothing under it: the commits wait, and the sentence has the room of the longest.
  const { shown, again, ...lists } = useKept(at >= 0 && was > at ? items.slice(at, was).reverse() : [], c => c.hash)
  const commit = (hash: string, text = hash.slice(0, 8)) => items.some(c => c.hash === hash)
    ? <button type="button" className="text-left font-mono underline underline-offset-2" onClick={() => go({ kind: 'intent', project: unit.project, intent: unit.id, view: 'code', line: line.id, commit: hash })} data-commit-link="">{text}</button>
    : <span className="font-mono">{text}</span>
  const fact = (k: 'merge' | 'commit' | 'before' | 'reviewed' | 'findings', body: ReactNode) => (
    <>
      <dt className="text-ink-2">{t(`gate.fact.${k}`)}</dt>
      <dd className="min-w-0 wrap-anywhere" data-fact={k}>{body}</dd>
    </>
  )
  const ran = (list: Ran[]) => list.map((x, k) => <Fragment key={x.task}>{k > 0 && ' · '}{kindName(t, unit.tasks.find(y => y.id === x.task)?.its ?? x)} {chip(x.task)}</Fragment>)
  // The tests run on the commit are no review of it.
  const tests = shows.reviews.filter(x => x.kind === 'tests'), reviews = shows.reviews.filter(x => x.kind !== 'tests')
  const f = shows.findings
  const accepted = f.accepted > 0 && t(f.unhandled > f.open ? 'gate.accepted.some' : 'gate.accepted.all', { accepted: merges('merges.findings.accepted', { count: f.accepted }), left: merges('merges.unhandled', { count: f.unhandled - f.open }) })
  const rest = (['rejected', 'deferred'] as const).map(k => f[k] > 0 && merges(`merges.findings.${k}`, { count: f[k] }))
  return (
    <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1 text-xs" data-merge-facts="">
      {fact('merge', <>
        <Slot text={t('gate.into', { branch: slot(0), base: slot(1) })}>{[line.branch, line.base].map(b => <span key={b} className="font-mono">{visible(b)}</span>)}</Slot>
        {repository && <span className="text-ink-2"> ({visible(repository)})</span>}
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
        <Slot text={t('gate.before', { commit: slot(0), gate: slot(1) })}>{[commit(before.commit), chip(before.gate)]}</Slot>
        <p>{shown.length > 0 ? t('gate.since', { count: shown.length }) : t('gate.sinceUnknown')}</p>
        {shown.length > 0 && <ul className="max-h-40 overflow-y-auto">{shown.map(({ row: c }) => <li key={c.hash}>{commit(c.hash)} <span lang={contentLang(c.subject)}>{visible(c.subject)}</span></li>)}</ul>}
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
