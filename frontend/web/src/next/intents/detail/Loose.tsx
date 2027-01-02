// The panel of a commit that is no task's (page.md 5.1b), in a task's place under the flow: what
// it is, and the choice of the task it belongs to. The gap is closed by saying so; nothing is
// rewritten. Once it is a task's, that task stands where the choice was.
import { useMemo } from 'react'
import { visible } from '@/content/visible'
import { contentLang } from '@/i18n'
import { Choice } from '@/ui/Choice'
import { Icon } from '@/ui/Icon'
import { useAct } from '../../api/act'
import * as calls from '../../api/calls'
import type { Line, TaskRow } from '../../api/wire'
import { format, type Address } from '../../app/address'
import { FailedRead, NotHere, Placeholder, RefusalLine } from '../../app/frames'
import { go } from '../../app/route'
import { useEscape } from '../../lib/escape'
import { looseOf, ownersOf, type Commits } from '../commits'
import { taskName } from '../graph'
import { kindIcon, looseName } from '../kinds'
import { useIntentText } from '../text'
import { CommitLine, useUnread } from './Commits'
import { HeadEnd, Sides } from './TaskDetail'

export function LoosePanel({ address, hash, intentNo, lines, rows, commits, failed, narrow }: { address: Extract<Address, { kind: 'intent' }>; hash: string; intentNo: number; lines: Line[]; rows: TaskRow[] | undefined; commits: Commits | undefined; /** The read of `rows`. */ failed?: { error: unknown; retry: () => void }; narrow: boolean }) {
  const { t } = useIntentText()
  const act = useAct()
  const unread = useUnread()
  const { project, intent } = address
  const close = () => go({ kind: 'intent', project, intent, view: 'flow' })
  useEscape('panel', close)
  const c = useMemo(() => commits && rows && looseOf(commits, () => null, rows).find(c => c.hash === hash), [commits, rows, hash])
  const of = c && rows && ownersOf(rows, intentNo)(c)?.task
  const owner = rows?.find(r => r.id === of)
  const line = lines.find(l => l.id === c?.line)
  const read = commits !== undefined && rows !== undefined
  const look = c?.quiet === false && !owner ? 'loose' : 'quiet'
  // Of a line not read it may be one.
  const not = lines.flatMap(l => { const r = commits?.get(l.id); return r && 'error' in r ? [unread(l, r)] : [] })
  return (
    <div className="@container/task mx-2 mt-1 mb-2 flex min-h-0 flex-1 flex-col overflow-y-auto rounded-md border border-line bg-surface" data-loose={hash}>
      <div className="flex flex-none items-center gap-1.5 px-3 py-2 text-sm font-semibold" data-panel-head="">
        {/* While the tasks are read either word may be wrong; of one that is not here, and when they could not be read, only "commit" is true. */}
        {(read || failed) && <Icon name={kindIcon({ kind: 'implement' }, look)} />}
        <span className="min-w-0 flex-1 truncate">{read || failed ? looseName(t, look) : <span aria-hidden className="inline-block h-3 w-20 rounded-sm bg-sunken align-middle" data-placeholder="" />} · <span className="font-mono">{hash.slice(0, 8)}</span></span>
        <HeadEnd link={new URL(format({ kind: 'intent', project, intent, commit: hash }), window.location.href).href} onClose={close} narrow={narrow} />
      </div>
      {c && rows ? (
        <Sides
          input={<>
            {!owner && <div className="text-xs text-ink-2">{t('io.unknownInput')}</div>}
            <div className="mt-2 flex min-h-7 items-center gap-2 text-xs">
              {t('io.linkTo')}
              {owner ? <button type="button" className="min-w-0 truncate underline underline-offset-2" onClick={() => go({ kind: 'intent', project, intent, task: owner.id })} data-owner=""><span className="font-mono">{taskName(intentNo, owner)}</span> {visible(owner.title)}</button> : (
                <Choice
                  label={t('io.linkTo')}
                  value=""
                  placeholder="…"
                  onChange={task => void act.run(() => calls.linkCommit(task, hash))}
                  options={rows.filter(r => r.line === c.line && r.kind !== 'gate').map(r => ({ value: r.id, label: visible(`${taskName(intentNo, r)} ${r.title}`), lang: contentLang(r.title) }))}
                  className="h-7 w-auto max-w-[60%] text-xs"
                />
              )}
            </div>
            {act.error !== null && <RefusalLine error={act.error} />}
          </>}
          output={<>
            <CommitLine c={c} />
            {line && <div className="mt-1 font-mono text-xs text-ink-2">{visible(line.branch)}</div>}
          </>}
        />
      ) : failed ? <FailedRead {...failed} /> : !read ? <Placeholder /> : not.length > 0 ? <p className="px-3 text-xs text-ink-2">{not[0]}</p> : <NotHere />}
    </div>
  )
}
