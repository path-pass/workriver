// A task's commits in its panel (page.md 5.1b), in the present page's words: at the head of its
// Output, and as the files they changed in the Input of a review of it. Over what is being read
// they are a list that keeps its rows (lib/kept.ts, page.md 10).
import { useRef, type ReactNode } from 'react'
import { visible } from '@/content/visible'
import { contentLang } from '@/i18n'
import * as calls from '../../api/calls'
import { useAct } from '../../api/act'
import type { Commit, Line } from '../../api/wire'
import { RefusalLine, useRefusalWords } from '../../app/frames'
import { LINK, Redraw } from '../../app/Placed'
import { useHint } from '../../code/hint'
import { useCodeText } from '../../code/text'
import { changes, useKept } from '../../lib/kept'
import type { TaskCommit, TaskCommits, Unread } from '../commits'
import { useIntentText } from '../text'

/** `list`: undefined while it is read. */
export interface Made { list: TaskCommits | Unread | undefined; line: Line }

const NONE: TaskCommit[] = []

/** Why a line's commits are not there; where no code of it has arrived, as its code page says it. */
export function useUnread() {
  const { t } = useIntentText()
  const hint = useHint()
  const failure = useRefusalWords()
  return (line: Line, { error, there }: Unread) => (there ? hint(line, { ...there, copy: { state: 'none' } }, undefined) ?? failure(error) : t('io.notRead'))
}

/** What of them is drawn: as they are now until something is `under` them; then what came waits. `list`: takes the focus from `redraw`. `not`: the line that says why they are not there, else `now`; that no code has arrived only where it is `awaited`. */
function useCommitRows(made: Made, under: boolean, awaited = true) {
  const words = useUnread()
  const read = made.list && !('error' in made.list) ? made.list : undefined
  const why = made.list && 'error' in made.list && (awaited || !made.list.there) ? words(made.line, made.list) : null
  // The room of what it said stays until the commits that came are taken: what stands under it would move.
  const said = useRef(why)
  if (why || !under) said.current = why
  const not = (now?: ReactNode) => why ?? (said.current ? <span className="grid *:col-start-1 *:row-start-1"><span className="invisible">{said.current}</span><span>{now}</span></span> : now)
  const items = read?.items ?? NONE
  const { shown, own, again, ...lists } = useKept(items, c => c.hash, under ? '' : items.map(c => c.hash).join())
  const list = useRef<HTMLDivElement>(null)
  return { read, not, shown, own, list, redraw: under && <Redraw count={changes(lists)} onAct={() => { said.current = null; again(); list.current?.focus() }} /> }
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

/** `awaited`: the task is to change code, so that none has arrived is said. */
export function Committed({ task, made, under, awaited }: { task: string; made: Made; under: boolean; awaited: boolean }) {
  const { t } = useIntentText()
  const { t: code } = useCodeText()
  const act = useAct()
  const kept = useCommitRows(made, under, awaited)
  const unlink = async (hash: string) => { if (await act.run(() => calls.unlinkCommit(hash, task))) kept.own(hash, 'goes') }
  const not = kept.not()
  return (
    <div ref={kept.list} tabIndex={-1} className="outline-none">
      {not && <div className="text-xs text-ink-2">{not}</div>}
      {kept.shown.map(({ row: c }) => (
        <CommitLine key={c.hash} c={c}>
          {c.byHand && <> · {t('io.linked')} · <button type="button" className={LINK} disabled={act.busy} onClick={() => void unlink(c.hash)}>{t('io.unlink')}</button></>}
        </CommitLine>
      ))}
      {kept.read?.more && <div className="text-xs text-ink-2">{code('moreCommits')}</div>}
      {act.error !== null && <RefusalLine error={act.error} />}
      {kept.redraw}
    </div>
  )
}

/** `over`: the review is, so that none found now is not "none yet". */
export function Changed({ made, over }: { made: Made; over: boolean }) {
  const { t } = useIntentText()
  const kept = useCommitRows(made, true)
  const each = kept.shown.flatMap(s => (s.row.changed && !s.row.changed.merge ? [s.row.changed] : []))
  const paths = [...new Set(each.flatMap(c => c.paths))]
  const cut = each.some(c => c.paths.length < c.files)
  // By what was read last, and by its counts: a path may be left out, and what came may wait.
  const { read } = kept
  const some = read?.items.some(c => c.changed && !c.changed.merge && c.changed.files > 0)
  const none = kept.not(read && made.line.state === 'open' && !read.more && !over && !some && t('io.noChanges'))
  return (
    <div ref={kept.list} tabIndex={-1} className="outline-none">
      {paths.length > 0 || cut ? <div className="font-mono text-xs text-ink-2" data-changed="">{paths.map(visible).join(t('io.sep'))}{cut && ' …'}</div> : <div className="min-h-4 text-xs text-ink-2" data-changed="">{none}</div>}
      {kept.redraw}
    </div>
  )
}
