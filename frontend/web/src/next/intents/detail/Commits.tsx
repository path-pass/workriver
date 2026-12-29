// A task's commits in its panel (page.md 5.1b), in the present page's words: at the head of its
// Output, and as the files they changed in the Input of a review of it. Over what is being read
// they are a list that keeps its rows (lib/kept.ts, page.md 10).
import { useRef, type ReactNode } from 'react'
import { visible } from '@/content/visible'
import { contentLang } from '@/i18n'
import * as calls from '../../api/calls'
import { useAct } from '../../api/act'
import type { Commit } from '../../api/wire'
import { RefusalLine } from '../../app/frames'
import { LINK, Redraw } from '../../app/Placed'
import { useCodeText } from '../../code/text'
import { changes, useKept } from '../../lib/kept'
import type { TaskCommit, TaskCommits } from '../commits'
import { useIntentText } from '../text'

/** `list`: undefined while it is read, null when it cannot be. `open`: its line is. */
export interface Made { list: TaskCommits | null | undefined; open: boolean }

const NONE: TaskCommit[] = []

/** As they are now until something is `under` them; then what came waits. `list`: takes the focus from `redraw`. */
function useCommitRows(made: Made, under: boolean) {
  const items = made.list?.items ?? NONE
  const { shown, own, again, ...lists } = useKept(items, c => c.hash, under ? '' : items.map(c => c.hash).join())
  const list = useRef<HTMLDivElement>(null)
  return { shown, own, list, redraw: under && <Redraw count={changes(lists)} onAct={() => { again(); list.current?.focus() }} /> }
}

/** One commit: its subject, its files and its lines; `children`: what else is said of it. */
export function CommitLine({ c, children }: { c: Commit; children?: ReactNode }) {
  const { t, num } = useIntentText()
  const { files, add, del } = c.changed ?? { files: 0, add: 0, del: 0 }
  return (
    <div data-commit={c.hash}>
      <span lang={contentLang(c.subject)}>{visible(c.subject)}</span>
      <span className="text-xs text-ink-2"> · <span className="whitespace-nowrap">{t('io.files', { count: files })}</span> +{num(add)} −{num(del)}{children}</span>
    </div>
  )
}

export function Committed({ task, made, under }: { task: string; made: Made; under: boolean }) {
  const { t } = useIntentText()
  const { t: code } = useCodeText()
  const act = useAct()
  const kept = useCommitRows(made, under)
  const unlink = async (hash: string) => { if (await act.run(() => calls.unlinkCommit(hash, task))) kept.own(hash, 'goes') }
  return (
    <div ref={kept.list} tabIndex={-1} className="outline-none">
      {made.list === null && <div className="text-xs text-ink-2">{t('io.notRead')}</div>}
      {kept.shown.map(({ row: c }) => (
        <CommitLine key={c.hash} c={c}>
          {c.byHand && <> · {t('io.linked')} · <button type="button" className={LINK} disabled={act.busy} onClick={() => void unlink(c.hash)}>{t('io.unlink')}</button></>}
        </CommitLine>
      ))}
      {made.list?.more && <div className="text-xs text-ink-2">{code('moreCommits')}</div>}
      {act.error !== null && <RefusalLine error={act.error} />}
      {kept.redraw}
    </div>
  )
}

/** `over`: the review is, so that none found now is not "none yet": its task's line may be merged. */
export function Changed({ made, over }: { made: Made; over: boolean }) {
  const { t } = useIntentText()
  const kept = useCommitRows(made, true)
  const each = kept.shown.flatMap(s => (s.row.changed && !s.row.changed.merge ? [s.row.changed] : []))
  const paths = [...new Set(each.flatMap(c => c.paths))]
  const cut = each.some(c => c.paths.length < c.files)
  // By what was read last, and by its counts: a path may be left out, and what came may wait.
  const some = made.list?.items.some(c => c.changed && !c.changed.merge && c.changed.files > 0)
  const none = made.list === null ? t('io.notRead') : made.list && made.open && !made.list.more && !over && !some && t('io.noChanges')
  return (
    <div ref={kept.list} tabIndex={-1} className="outline-none">
      {paths.length > 0 || cut ? <div className="font-mono text-xs text-ink-2" data-changed="">{paths.map(visible).join(t('io.sep'))}{cut && ' …'}</div> : <div className="min-h-4 text-xs text-ink-2" data-changed="">{none}</div>}
      {kept.redraw}
    </div>
  )
}
