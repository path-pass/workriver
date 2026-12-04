// The left column (page.md 4): one level at a time. Level one, the projects; level two, one
// project as the column's head and its intents under it. The brand and "go to" over both; the
// footer under both. It is the one place the projects and the intents are listed.
import { useEffect, useRef, useState, type KeyboardEvent } from 'react'
import { ChevronLeft, ChevronRight, Ellipsis, PanelLeftClose, Plus, Search, Waves } from 'lucide-react'
import { Virtuoso } from 'react-virtuoso'
import { cn } from '@/lib/utils'
import { contentLang } from '@/i18n'
import { useAct } from '../api/act'
import * as calls from '../api/calls'
import { going, Stopped } from '../api/live'
import type { Page } from '../api/pages'
import type { Intent, Machine } from '../api/types'
import { useLive } from '../api/useLive'
import type { Address } from '../app/address'
import { FailedRead, Placeholder, RefusalLine } from '../app/frames'
import { NEED, PICKED } from '../app/roles'
import { perfMark } from '../app/perf'
import { go } from '../app/route'
import { AddProject, NewIntent } from './acts'
import { Footer } from './Footer'
import { IntentRow, focusRow } from './IntentRow'
import { ManagerLine } from './ManagerLine'
import { ProjectSettings } from './ProjectSettings'
import { Settings } from './Settings'
import { projectLevel, projectRows, type ProjectLevel } from './sources'
import { useProjectsText } from './text'
import { rankFor } from './words'

export interface ColumnProps {
  /** The project whose level two is shown; null: level one. */
  level: string | null
  setLevel: (project: string | null) => void
  address: Address
  /** Folds the column; none where it does not fold (narrow). */
  fold?: () => void
  goTo: () => void
}

export function Column({ level, setLevel, address, fold, goTo }: ColumnProps) {
  const { t } = useProjectsText()
  const [settings, setSettings] = useState(false)
  const machinesOpen = address.kind === 'machines'
  return (
    <div
      className="flex min-h-0 flex-1 flex-col"
      onKeyDown={(e: KeyboardEvent) => {
        // Esc on the left column goes back to the projects; a dialog's Esc is its own.
        if (e.key === 'Escape' && level !== null && !e.defaultPrevented) {
          e.preventDefault()
          setLevel(null)
        }
      }}
    >
      <div className="flex flex-none items-center gap-2 px-4 pt-3.5 pb-2.5 text-[15px] font-[600]">
        <Waves aria-hidden size={16} strokeWidth={1.6} />
        workriver
        {fold && (
          <button type="button" aria-label={t('fold')} className="ml-auto flex size-6 items-center justify-center rounded-sm text-rail-ink-2 hover:bg-rail-2 hover:text-rail-ink" onClick={fold}>
            <PanelLeftClose aria-hidden size={15} strokeWidth={1.5} />
          </button>
        )}
      </div>
      <button type="button" className="mx-3 mb-2.5 flex flex-none items-center gap-2 rounded-sm bg-rail-2 px-2.5 py-1.5 text-left text-xs text-rail-ink-2 hover:text-rail-ink" onClick={goTo}>
        <Search aria-hidden size={13} strokeWidth={1.5} />
        {t('goTo')}
        <kbd className="ml-auto font-sans">⌘K</kbd>
      </button>
      {level === null ? <LevelOne setLevel={setLevel} /> : <LevelTwo project={level} address={address} back={() => setLevel(null)} />}
      <Footer machinesOpen={machinesOpen} openMachines={() => go({ kind: 'machines' })} openSettings={() => setSettings(true)} />
      <Settings open={settings} onOpenChange={setSettings} />
    </div>
  )
}

/** A filter by name and title over the level shown. */
function useFilter() {
  const [q, setQ] = useState('')
  const match = (name: string, title: string) => {
    const s = q.trim().toLowerCase()
    return !s || name.toLowerCase().includes(s) || title.toLowerCase().includes(s)
  }
  return { q, setQ, match }
}

function FilterField({ q, setQ, label }: { q: string; setQ: (s: string) => void; label: string }) {
  return (
    <input
      value={q}
      onChange={e => setQ(e.target.value)}
      placeholder={label}
      aria-label={label}
      className="mx-4 mb-1.5 flex-none rounded-sm border border-rail-line bg-transparent px-2 py-1 text-xs text-rail-ink placeholder:text-rail-ink-2"
    />
  )
}

/** Level one: the projects, with "＋" at the list's head. */
function LevelOne({ setLevel }: { setLevel: (p: string) => void }) {
  const { t, num } = useProjectsText()
  const live = useLive('level-one', ['projects', 'agents'], 'everything', projectRows)
  const [adding, setAdding] = useState(false)
  const f = useFilter()
  const rows = live.data?.rows.filter(r => f.match('', r.project.title))
  useEffect(() => {
    if (live.data) perfMark('left:one')
  }, [live.data])
  return (
    <div className="flex min-h-0 flex-1 flex-col" data-level="one">
      <div className="mx-2 mb-1 flex flex-none items-center justify-between px-2 text-[11px] tracking-[.04em] text-rail-ink-2">
        <span>{t('projects')}</span>
        <button type="button" aria-label={t('w1.title')} title={t('w1.title')} className="flex h-5 w-[22px] items-center justify-center rounded-[5px] hover:bg-rail-2 hover:text-rail-ink" onClick={() => setAdding(true)}>
          <Plus aria-hidden size={14} strokeWidth={1.6} />
        </button>
      </div>
      {live.data && live.data.rows.length > 8 && <FilterField q={f.q} setQ={f.setQ} label={t('filter')} />}
      <div className="min-h-0 flex-1 overflow-y-auto pb-2">
        {live.error !== undefined && live.data === undefined ? (
          <FailedRead error={live.error} retry={live.retry} dark />
        ) : rows === undefined ? (
          <Placeholder dark />
        ) : live.data!.rows.length === 0 ? (
          <p className="px-4 py-2 text-xs text-rail-ink-2">{t('noProjects')}</p>
        ) : (
          rows.map(r => (
            <div key={r.project.id} className="row relative mx-2 my-0.5 rounded-sm" data-project={r.project.title}>
              <button
                type="button"
                className="row-main flex w-full flex-col gap-0.5 rounded-sm px-2 py-[7px] text-left"
                onClick={() => {
                  setLevel(r.project.id)
                  go({ kind: 'project', project: r.project.id })
                }}
                onKeyDown={e => {
                  if (e.altKey && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
                    e.preventDefault()
                    focusRow(e.currentTarget, e.key === 'ArrowUp' ? -1 : 1)
                  }
                }}
              >
                <span className="flex items-center gap-1.5">
                  <span className="min-w-0 flex-1 truncate text-sm" lang={contentLang(r.project.title)}>
                    {r.project.title}
                  </span>
                  {r.needs !== undefined && r.needs > 0 && <span className={NEED}>{r.needs > 99 ? '99+' : num(r.needs)}</span>}
                  <ChevronRight aria-hidden size={14} className="flex-none text-rail-ink-2" />
                </span>
                {r.underWay !== undefined && <span className="text-xs text-rail-ink-2">{t('underWay', { count: r.underWay })}</span>}
              </button>
              <div className="px-2 pb-1.5">
                <ManagerLine project={r.project.id} manager={r.manager} />
              </div>
            </div>
          ))
        )}
        {live.data?.archived !== undefined && live.data.archived > 0 && <p className="mx-4 my-1 text-xs text-rail-ink-2">{t('archived', { count: live.data.archived })}</p>}
      </div>
      {adding && <AddProject open onOpenChange={o => !o && setAdding(false)} />}
    </div>
  )
}

/** Level two: one project as the column's head, its intents under way under it. */
function LevelTwo({ project, address, back }: { project: string; address: Address; back: () => void }) {
  const { t, num } = useProjectsText()
  const live = useLive(`level-two:${project}`, ['projects', 'work', 'agents'], { project }, life => projectLevel(project, life))
  const [menu, setMenu] = useState(false)
  const [adding, setAdding] = useState(false)
  const pickedProject = address.kind === 'project' && address.project === project
  const pickedIntent = address.kind === 'intent' && address.project === project ? address.intent : null
  const d = live.data
  useEffect(() => {
    if (d) perfMark('left:two')
  }, [d])
  return (
    <div className="flex min-h-0 flex-1 flex-col" data-level="two">
      <div className="flex-none border-b border-rail-line px-2 pb-2.5 mb-1.5">
        <button type="button" className="row mb-2 flex w-full items-center justify-between gap-1.5 rounded-sm px-2 py-1 text-left text-sm text-rail-ink" onClick={back}>
          <span className="flex items-center gap-1">
            <ChevronLeft aria-hidden size={14} />
            {t('allProjects')}
          </span>
          {d?.othersNeed !== undefined && d.othersNeed > 0 && (
            <span className="inline-flex items-center gap-1.5 text-xs text-rail-ink-2">
              {t('otherProjects')}
              <span className={NEED}>{d.othersNeed > 99 ? '99+' : num(d.othersNeed)}</span>
            </span>
          )}
        </button>
        {live.error !== undefined && d === undefined ? (
          <FailedRead error={live.error} retry={live.retry} dark />
        ) : d === undefined ? (
          <Placeholder rows={2} dark />
        ) : (
          <>
            <div className="flex items-center gap-2 px-2">
              <h2 className="min-w-0 flex-1 truncate text-[17px] font-[650] tracking-[.01em]" lang={contentLang(d.project.title)}>
                {d.project.title}
              </h2>
              <button type="button" aria-label={t('projectMenu')} title={t('projectMenu')} className="flex h-[22px] w-6 items-center justify-center rounded-[5px] text-rail-ink-2 hover:bg-rail-2 hover:text-rail-ink" onClick={() => setMenu(true)}>
                <Ellipsis aria-hidden size={15} />
              </button>
            </div>
            <div className="px-2 pt-0.5">
              <ManagerLine project={project} manager={d.manager} />
            </div>
            <button
              type="button"
              aria-current={pickedProject ? 'page' : undefined}
              className={cn('row mt-2 flex w-full items-center gap-1.5 rounded-sm px-2 py-[5px] text-left text-xs text-rail-ink', pickedProject && PICKED)}
              onClick={() => go({ kind: 'project', project })}
            >
              <span className="picked-title flex-none whitespace-nowrap">{t('projectPage')}</span>
              <span className="min-w-0 truncate text-rail-ink-2">{t('projectPageParts')}</span>
              <ChevronRight aria-hidden size={13} className="ml-auto flex-none text-rail-ink-2" />
            </button>
            <ProjectSettings project={d.project} machines={d.machines} open={menu} onOpenChange={setMenu} />
          </>
        )}
      </div>
      {d && <Intents level={d} picked={pickedIntent} add={() => setAdding(true)} />}
      {d && adding && <NewIntent open onOpenChange={o => !o && setAdding(false)} project={d.project} machines={d.machines} />}
    </div>
  )
}

/** Level two's list: every intent under way, in rank order; the ended ones folded under it. */
function Intents({ level, picked, add }: { level: ProjectLevel; picked: string | null; add: () => void }) {
  const { t } = useProjectsText()
  const f = useFilter()
  const [dragging, setDragging] = useState<string | null>(null)
  const [ended, setEnded] = useState(false)
  // W11: one move at a time for the list; its refusal, or a place no rank can give, on the moved row.
  const ranking = useAct()
  const [moved, setMoved] = useState<{ id: string; tied?: { above: string; below: string } } | null>(null)
  const shown = level.intents.filter(i => f.match(`i${i.no}`, i.title))
  const machine = (id: string | null): Machine | undefined => level.machines.find(m => m.id === id)
  /** W11: the intent moved to just before `before` (or to the end). */
  const moveTo = (id: string, before: string | null) => {
    const list = level.intents
    const x = list.find(i => i.id === id)
    if (!x || before === id || ranking.busy) return
    const rest = list.filter(i => i.id !== id)
    const at = before === null ? rest.length : rest.findIndex(i => i.id === before)
    if (at < 0) return
    const above = rest[at - 1]
    const below = rest[at]
    const rank = rankFor(x, above, below)
    ranking.clear()
    if (rank === null) {
      setMoved({ id, tied: { above: `i${above!.no}`, below: `i${below!.no}` } })
      return
    }
    setMoved({ id })
    void ranking.run(() => calls.rankIntent(id, rank))
  }
  const move = (i: Intent, by: -1 | 1) => {
    const list = level.intents
    const k = list.findIndex(x => x.id === i.id)
    const to = k + by
    if (to < 0 || to >= list.length) return
    moveTo(i.id, by < 0 ? list[to]!.id : (list[to + 1]?.id ?? null))
  }
  const note = (i: Intent) =>
    moved?.id !== i.id ? null : moved.tied ? (
      <p role="alert" className="px-2 pb-1.5 text-xs text-rail-ink">
        {t('rankTied', { name: `i${i.no}`, ...moved.tied })}
      </p>
    ) : ranking.error !== null ? (
      <div className="px-2 pb-1.5">
        <RefusalLine error={ranking.error} dark />
      </div>
    ) : null
  const fold = <EndedFold context={{ level, picked, ended, setEnded }} />
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="mx-2 mb-1 flex flex-none items-center justify-between px-2 text-[11px] tracking-[.04em] text-rail-ink-2">
        <span>{t('intents')}</span>
        <button type="button" aria-label={t('w8.title')} title={t('w8.title')} className="flex h-5 w-[22px] items-center justify-center rounded-[5px] hover:bg-rail-2 hover:text-rail-ink" onClick={add}>
          <Plus aria-hidden size={14} strokeWidth={1.6} />
        </button>
      </div>
      {level.intents.length > 8 && <FilterField q={f.q} setQ={f.setQ} label={t('filter')} />}
      <div className="min-h-0 flex-1" data-intents="">
        {level.intents.length === 0 ? (
          // Nothing under way: the ended ones are still reached here.
          <>
            <p className="px-4 py-2 text-xs text-rail-ink-2">{t('noIntents')}</p>
            {fold}
          </>
        ) : (
          <Virtuoso
            style={{ height: '100%' }}
            data={shown}
            computeItemKey={(_, i) => i.id}
            itemContent={(_, i) => (
              <IntentRow
                intent={i}
                machine={machine(i.machine)}
                machines={level.machines}
                picked={i.id === picked}
                draggable={!f.q}
                dragOver={dragging !== null && dragging !== i.id}
                onDragStart={() => setDragging(i.id)}
                onDragEnd={() => setDragging(null)}
                onDrop={() => {
                  if (dragging) moveTo(dragging, i.id)
                  setDragging(null)
                }}
                move={by => move(i, by)}
                note={note(i)}
              />
            )}
            context={{ level, picked, ended, setEnded }}
            components={{ Footer: EndedFold }}
          />
        )}
      </div>
    </div>
  )
}

interface FoldContext {
  level: ProjectLevel
  picked: string | null
  ended: boolean
  setEnded: (e: boolean) => void
}

/** "ended (N)" at the end of the list, folded; one component, so the list keeps it mounted. */
function EndedFold({ context: c }: { context?: FoldContext }) {
  const { t } = useProjectsText()
  if (!c) return null
  return (
    <div className="pb-2">
      <button type="button" aria-expanded={c.ended} className="mx-4 my-1 text-xs text-rail-ink-2 hover:text-rail-ink" onClick={() => c.setEnded(!c.ended)}>
        {c.ended ? '▾' : '›'} {c.level.ended !== undefined ? t('endedCount', { count: c.level.ended }) : t('ended')}
      </button>
      {c.ended && <Ended project={c.level.project.id} machines={c.level.machines} picked={c.picked} />}
    </div>
  )
}

/**
 * The ended intents (done, abandoned), read in pages when unfolded. The pages shown are one
 * view (rule 4): "more" asks for one page more, one request at a time; a notice reads every
 * page shown again, from the first, so no row is shown twice or stale; a refused page shows
 * in place with "try again".
 */
function Ended({ project, machines, picked }: { project: string; machines: Machine[]; picked: string | null }) {
  const { t } = useProjectsText()
  // How many pages the reader shows; "more" asks for one more than it has.
  const want = useRef(1)
  const live = useLive(`ended:${project}`, ['work'], { project }, async life => {
    const pages: Page<Intent>[] = []
    let after: string | undefined
    try {
      for (let k = 0; k < want.current; k++) {
        if (k > 0) going(life)
        const p = await calls.endedIntents(project, after)
        pages.push(p)
        if (!p.next) break
        after = p.next
      }
    } catch (e) {
      // A later page refused: the pages before it are shown, and the refusal in place of "more".
      if (pages.length === 0 || e instanceof Stopped) throw e
      return { pages, refused: e }
    }
    return { pages, refused: null as unknown }
  })
  const [, asked] = useState(0)
  if (live.error !== undefined && live.data === undefined) return <FailedRead error={live.error} retry={live.retry} dark />
  if (live.data === undefined) return <Placeholder rows={2} dark />
  const { pages, refused } = live.data
  const seen = new Set<string>()
  const all = pages.flatMap(p => p.items).filter(i => !seen.has(i.id) && seen.add(i.id))
  const next = pages[pages.length - 1]?.next
  // One page more is on its way until the answer has it (or ended, or was refused).
  const asking = want.current > pages.length && !!next && refused === null
  const more = () => {
    if (asking) return
    want.current = pages.length + 1
    asked(n => n + 1)
    live.retry()
  }
  return (
    <div data-ended="">
      {all.length === 0 && <p className="px-4 py-1 text-xs text-rail-ink-2">{t('noEnded')}</p>}
      {all.map(i => (
        <IntentRow key={i.id} intent={i} machine={machines.find(m => m.id === i.machine)} machines={machines} picked={i.id === picked} />
      ))}
      {refused !== null ? (
        <FailedRead error={refused} retry={live.retry} dark />
      ) : (
        next && (
          <button type="button" disabled={asking} className="mx-4 my-1 text-xs text-rail-ink-2 hover:text-rail-ink disabled:opacity-60" onClick={more}>
            {t('more')}
          </button>
        )
      )}
    </div>
  )
}
