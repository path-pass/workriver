// The line key (page.md 5.1): one entry per line, in the order the lines were made, the one
// place of a line's facts: its branch (a line with no repository, its title), its repository,
// where it stands and its merge requests' results, each a link to the project's merges. A spike says
// so in place of results, and once closed shows the start of its handoff. Lines have no colour.
// A picked line has a strip under the key (PickedLine.tsx).
//
// A click on an entry picks the line: its nodes are marked and the rest dimmed (Flow); a second
// click, or Esc, shows all again. With more lines than fit in one row it shows what fits and
// "+ N more", which opens it whole with a filter by branch. "fold" folds it to a few words,
// remembered in this browser for every intent until it is opened.
import { useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { ChevronLeft, ChevronRight } from 'lucide-react'
import { Slot, SLOT } from '@/content/Chips'
import { visible } from '@/content/visible'
import { contentLang } from '@/i18n'
import { remember } from '@/lib/storage'
import { cn } from '@/lib/utils'
import * as calls from '../api/calls'
import type { Line, MergeRequest, Repository } from '../api/wire'
import { useLive } from '../api/useLive'
import { keptText } from '../app/kept'
import { go } from '../app/route'
import { PickedLine } from './PickedLine'
import { useIntentText } from './text'

const FOLDED = 'workriver.next.line-key-folded'

/** What a line is called on the page: its branch, or its title when it has none. */
export const lineName = (l: Line) => l.branch ?? l.title

/** A spike is a line whose branch is `spike/…` (decision 131): never merged. */
export const isSpike = (l: Line) => l.branch?.startsWith('spike/') ?? false

type KeyProps = { project: string; lines: Line[]; requests: MergeRequest[]; picked: string | null; pick: (line: string) => void }

/** The key, and under it the strip of the picked line. `ends`: whether the user can end one now. */
export function LineKey({ ends, ...props }: KeyProps & { ends: boolean }) {
  const line = props.lines.find(l => l.id === props.picked)
  return (
    <>
      <Key {...props} />
      {line && <PickedLine key={line.id} project={props.project} line={line} ends={ends} />}
    </>
  )
}

/** What is said `now`, in the room of the longest of `says`: what is beside it stays where it is. Its place is an inline grid. */
const inRoom = (says: Record<string, ReactNode>, now: string | undefined, className?: string) =>
  Object.entries(says).map(([k, w]) => <span key={k} className={cn('[grid-area:1/1]', className, k !== now && 'invisible')}>{w}</span>)

/** Where a line stands (task-panel.md 2.16): open, as its read worked it out; one that is never merged is ready to close. */
function Stands({ line }: { line: Line }) {
  const { t } = useIntentText()
  const ready = isSpike(line) || !line.branch ? 'readyClose' : 'ready'
  const now = line.state !== 'open' ? line.state : line.standing === 'ready' ? ready : line.standing
  return (
    <span className={cn('inline-grid text-left', now === ready ? 'text-water-ink' : 'text-ink-2')} data-stands={now}>
      {inRoom(Object.fromEntries((['working', 'waiting', ready, 'closed', 'dropped'] as const).map(w => [w, t(`key.state.${w}`)])), now)}
    </span>
  )
}

function Key({ project, lines, requests, picked, pick }: KeyProps) {
  const { t } = useIntentText()
  const [folded, setFolded] = useState(() => keptText(FOLDED) === '1')
  const [whole, setWhole] = useState(false)
  const ordered = useMemo(() => [...lines].sort((a, b) => a.no - b.no), [lines])
  const fold = (f: boolean) => {
    again()
    setFolded(f)
    remember(FOLDED, f ? '1' : '0')
  }
  const repos = useRepositories(project)
  const read = useLearned(project, ordered)
  // As the row was drawn with them: what is read later, of a spike closed or a merge asked for meanwhile, waits until the reader draws the row again.
  const [learned, setLearned] = useState(read)
  if (!learned && read) setLearned(read)
  const [asked, setAsked] = useState(requests)
  const again = () => {
    setLearned(read ?? learned)
    setAsked(requests)
  }
  const pickedLine = picked ? ordered.find(l => l.id === picked) : undefined
  if (ordered.length === 0) return null
  if (folded)
    return (
      <div className="flex flex-none items-center border-b border-line px-5 py-1.5 text-xs" data-line-key="" data-folded="">
        <button type="button" className="inline-flex items-center gap-1 rounded-sm border border-dashed border-line-2 px-2 py-0.5 text-ink" onClick={() => fold(false)}>
          <ChevronRight aria-hidden size={12} />
          {t('key.folded', { count: ordered.length })}
          {pickedLine && <span className="text-ink-2"> · {t('key.only', { line: visible(lineName(pickedLine)) })}</span>}
        </button>
      </div>
    )
  const entries = (ls: Line[]) => ls.map(l => <Entry key={l.id} project={project} repos={repos} line={l} requests={requests.filter(r => r.line === l.id && asked.some(a => a.id === r.id))} learned={learned?.get(l.id)} picked={l.id === picked} pick={pick} />)
  const show = (w: boolean) => {
    again()
    setWhole(w)
  }
  if (whole) return <Whole lines={ordered} entries={entries} close={() => show(false)} />
  return <Row lines={ordered} repos={repos} learned={learned} entries={entries} openWhole={() => show(true)} fold={() => fold(true)} />
}

/** One row: the entries that fit, then "+ N more" and "fold". `repos` and `learned`: read apart, and an entry is wider with them. */
function Row({ lines, repos, learned, entries, openWhole, fold }: { lines: Line[]; repos: Repository[] | undefined; learned: Taught | undefined; entries: (ls: Line[]) => React.ReactNode; openWhole: () => void; fold: () => void }) {
  const { t } = useIntentText()
  const row = useRef<HTMLDivElement>(null)
  const [fit, setFit] = useState(lines.length)
  // How many fit: measured with every entry drawn, again when the row's width or what the entries say changes.
  useLayoutEffect(() => {
    const el = row.current
    if (!el) return
    const measure = () => {
      const kids = [...el.querySelectorAll<HTMLElement>(':scope > [data-line]')]
      kids.forEach(k => (k.hidden = false))
      const right = el.getBoundingClientRect().right
      let n = 0
      for (const k of kids) {
        if (k.getBoundingClientRect().right > right + 0.5) break
        n++
      }
      // Room for "+ N more" when some do not fit: one entry fewer.
      const shown = n < kids.length ? Math.max(1, n - 1) : n
      kids.forEach((k, i) => (k.hidden = i >= shown))
      setFit(shown)
    }
    measure()
    const ro = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(measure)
    ro?.observe(el)
    return () => ro?.disconnect()
  }, [lines, repos, learned])
  const rest = lines.length - fit
  return (
    <div className="flex flex-none items-center gap-1.5 border-b border-line px-5 py-1.5 text-xs" data-line-key="">
      <div ref={row} className="flex min-w-0 flex-1 items-center gap-1.5 overflow-hidden">
        {entries(lines)}
      </div>
      {rest > 0 && (
        <button type="button" className="flex-none text-ink-2 underline decoration-dotted underline-offset-[3px] hover:text-ink" onClick={openWhole} data-more="">
          {t('key.more', { count: rest })}
        </button>
      )}
      <button type="button" className="ml-1 inline-flex flex-none items-center text-[11px] text-ink-2 hover:text-ink" onClick={fold} data-fold="">
        {t('key.fold')}
        <ChevronLeft aria-hidden size={12} />
      </button>
    </div>
  )
}

/** The key whole, wrapped, with a filter by branch. */
function Whole({ lines, entries, close }: { lines: Line[]; entries: (ls: Line[]) => React.ReactNode; close: () => void }) {
  const { t } = useIntentText()
  const [filter, setFilter] = useState('')
  const f = filter.trim().toLowerCase()
  const shown = f ? lines.filter(l => lineName(l).toLowerCase().includes(f)) : lines
  return (
    <div className="flex max-h-[40%] flex-none flex-col gap-1.5 overflow-auto border-b border-line px-5 py-1.5 text-xs" data-line-key="" data-whole="">
      <div className="flex items-center gap-2">
        <input
          type="search"
          className="h-6 w-56 rounded-sm border border-line bg-surface px-2 text-xs"
          placeholder={t('key.filter')}
          aria-label={t('key.filter')}
          value={filter}
          onChange={e => setFilter(e.target.value)}
          autoFocus
        />
        <button type="button" className="ml-auto text-ink-2 hover:text-ink" onClick={close}>
          {t('key.close')}
        </button>
      </div>
      <div className="flex flex-wrap items-center gap-1.5">{entries(shown)}</div>
    </div>
  )
}

/** A merge request's result in words: "merged a91e3b4", "failed", "withdrawn", "requested"; a link to the project's merges. */
function Result({ project, request: r }: { project: string; request: MergeRequest }) {
  const { t } = useIntentText()
  const sha = r.result && 'merged' in r.result.outcome ? r.result.outcome.merged.sha : null
  const now = sha ? 'merged' : r.result ? 'failed' : r.state
  const merged = <Slot text={t('key.merged', { sha: SLOT })}><span className="font-mono">{(sha ?? '0000000').slice(0, 7)}</span></Slot>
  return (
    <button type="button" className={cn('inline-grid min-w-0 text-left', sha ? 'text-water-ink' : 'text-ink-2')} onClick={() => go({ kind: 'project', project, view: 'merges' })} data-result={now}>
      {inRoom({ requested: t('key.requested'), withdrawn: t('key.withdrawn'), failed: t('key.failed'), merged }, now, 'truncate underline decoration-dotted underline-offset-[3px]')}
    </button>
  )
}

function Entry({ project, repos, line, requests, learned, picked, pick }: { project: string; repos: Repository[] | undefined; line: Line; requests: MergeRequest[]; learned: { of: string; text: string } | undefined; picked: boolean; pick: (line: string) => void }) {
  const { t } = useIntentText()
  const repo = line.repository ? repos?.find(r => r.id === line.repository)?.name : undefined
  const spike = isSpike(line)
  return (
    <span
      className={cn('inline-flex max-w-full flex-none items-center gap-1.5 whitespace-nowrap rounded-[6px] border bg-surface py-px pr-2', picked ? 'border-ink shadow-[inset_0_0_0_1px_var(--ink)]' : 'border-line')}
      data-line={line.id}
      data-line-state={line.state}
    >
      {/* Too narrow for all: the names are cut, never where it stands, and what is beside them only then. */}
      <button type="button" className={cn('inline-grid shrink-999 items-center gap-1.5 py-px pl-2 hover:text-ink', repo ? 'grid-cols-[minmax(0,auto)_minmax(0,auto)_auto]' : 'grid-cols-[minmax(0,auto)_auto]')} aria-pressed={picked} onClick={() => pick(line.id)}>
        <span className={cn(line.branch && 'font-mono', 'truncate text-ink')} lang={line.branch ? undefined : contentLang(line.title)} title={visible(lineName(line))}>
          {visible(lineName(line))}
        </span>
        {/* An id that the project read does not name (the read not back yet) shows nothing. */}
        {repo && <span className="truncate text-ink-2" title={visible(repo)}>{visible(repo)}</span>}
        <Stands line={line} />
      </button>
      {spike ? (
        <>
          <span className="min-w-0 truncate text-ink-2 italic">{t('key.spike')}</span>
          {learned && <Learned text={learned.text} over={line.handoff !== learned.of} />}
        </>
      ) : (
        requests.map(r => <Result key={r.id} project={project} request={r} />)
      )}
    </span>
  )
}

/** The project's repositories, read once per project (their names in the key). */
function useRepositories(project: string): Repository[] | undefined {
  const live = useLive(`flow-repositories:${project}`, ['projects'], () => calls.project(project))
  return live.data?.repositories
}

/** The first line of a closed spike's handoff, and which message it is of; by line. */
type Taught = ReadonlyMap<string, { of: string; text: string }>

/**
 * The first lines of the closed spikes' handoffs, undefined until they are read: one read for the key (in batches of
 * the API's limit, calls.beginnings), of the ids it shows; an entry reads nothing itself, and
 * folding or opening the key reads nothing again. A message does not change: no kind of notice.
 */
function useLearned(project: string, lines: Line[]): Taught | undefined {
  const ids = useMemo(() => [...new Set(lines.filter(l => isSpike(l) && l.state === 'closed' && l.handoff).map(l => l.handoff!))].sort(), [lines])
  const live = useLive(`flow-handoffs:${project}:${ids.join(',')}`, [], () => (ids.length ? calls.beginnings(ids) : Promise.resolve([])))
  return useMemo(() => {
    const first = new Map(live.data?.map(m => [m.id, m.text.split('\n').find(s => s.trim()) ?? '']))
    return live.data && new Map(lines.flatMap(l => (l.handoff && first.has(l.handoff) ? [[l.id, { of: l.handoff, text: first.get(l.handoff)! }] as const] : [])))
  }, [live.data, lines])
}

/** The start of a closed spike's handoff: "学到的：…". `over`: the line was opened again since; its room stays. */
function Learned({ text, over }: { text: string; over: boolean }) {
  const { t } = useIntentText()
  if (!text) return null
  return (
    <span className={cn('min-w-0 max-w-[32ch] truncate text-ink-2', over && 'invisible')} lang={contentLang(text)} title={visible(text)} data-learned="">
      {t('key.learned', { text: visible(text) })}
    </span>
  )
}
