// The three columns (page.md 3.1) and the narrow layouts (13): left 200 to 480 px (248 by
// default), dragged, remembered and folded with ⌘B; right 340 to 640 px (420), dragged,
// remembered and folded with ⌘\; the middle the rest.
//
// - ≥ 1280 px: three columns.
// - 960 to 1280 px: the left column folds to a strip that opens over the middle.
// - < 960 px: one column at a time and a bar at the bottom with three places, projects, work
//   and conversation; the conversation is shown first; the needs-you number is on "projects".
//
// The width is followed by media queries' change events: nothing polls.
import { useEffect, useState, type ReactNode } from 'react'
import { PanelLeft } from 'lucide-react'
import { cn } from '@/lib/utils'
import { useResize } from '@/lib/useResize'
import { NEED } from './roles'
import { useAppText } from './text'

export type Width = 'wide' | 'medium' | 'narrow'
export type Part = 'projects' | 'work' | 'conversation'

function widthNow(): Width {
  if (window.matchMedia('(min-width: 1280px)').matches) return 'wide'
  if (window.matchMedia('(min-width: 960px)').matches) return 'medium'
  return 'narrow'
}

/** The layout's width class, followed by media queries' change events. */
export function useWidth(): Width {
  const [w, setW] = useState<Width>(widthNow)
  useEffect(() => {
    const qs = [window.matchMedia('(min-width: 1280px)'), window.matchMedia('(min-width: 960px)')]
    const read = () => setW(widthNow())
    for (const q of qs) q.addEventListener('change', read)
    return () => {
      for (const q of qs) q.removeEventListener('change', read)
    }
  }, [])
  return w
}

export interface Folds {
  left: boolean
  right: boolean
  /** The left column opened over the middle (a strip's open state). */
  over: boolean
  part: Part
}

export function Columns({
  width,
  folds,
  setFolds,
  left,
  middle,
  right,
  needs,
}: {
  width: Width
  folds: Folds
  setFolds: (f: Folds) => void
  left: ReactNode
  middle: ReactNode
  right: ReactNode
  /** The needs-you number over all projects, for the narrow bar; absent until an answer has it. */
  needs?: number
}) {
  const { t, num } = useAppText()
  const l = useResize({ key: 'workriver.next.left', variable: '--next-left-w', def: 248, min: 200, max: 480, edge: 'right' })
  const r = useResize({ key: 'workriver.next.right', variable: '--next-right-w', def: 420, min: 340, max: 640, edge: 'left' })

  if (width === 'narrow') {
    const places: Part[] = ['projects', 'work', 'conversation']
    return (
      <div className="flex min-h-0 flex-1 flex-col" data-width="narrow">
        <div className="flex min-h-0 flex-1 flex-col">
          {folds.part === 'projects' && <div className="rail flex min-h-0 flex-1 flex-col bg-rail text-rail-ink">{left}</div>}
          {folds.part === 'work' && <div className="flex min-h-0 flex-1 flex-col">{middle}</div>}
          {folds.part === 'conversation' && <div className="flex min-h-0 flex-1 flex-col">{right}</div>}
        </div>
        <nav aria-label={t('narrow.bar')} className="flex flex-none border-t border-line bg-surface">
          {places.map(p => (
            <button
              key={p}
              type="button"
              aria-current={folds.part === p ? 'page' : undefined}
              className={cn('flex h-12 flex-1 items-center justify-center gap-1.5 text-xs', folds.part === p ? 'font-[600] text-you-ink shadow-[inset_0_2px_0_var(--you)]' : 'text-ink-2')}
              onClick={() => setFolds({ ...folds, part: p })}
            >
              {t(`narrow.${p}`)}
              {p === 'projects' && needs !== undefined && needs > 0 && <span className={NEED}>{needs > 99 ? '99+' : num(needs)}</span>}
            </button>
          ))}
        </nav>
      </div>
    )
  }

  const strip = width === 'medium' || folds.left
  return (
    <div className="relative flex min-h-0 flex-1" data-width={width}>
      {strip ? (
        <div className="rail flex w-11 flex-none flex-col items-center bg-rail pt-3 text-rail-ink">
          <button
            type="button"
            aria-label={t('left.open')}
            aria-expanded={width === 'medium' ? folds.over : false}
            className="flex size-8 items-center justify-center rounded-sm text-rail-ink-2 hover:bg-rail-2 hover:text-rail-ink"
            onClick={() => (width === 'medium' ? setFolds({ ...folds, over: !folds.over }) : setFolds({ ...folds, left: false }))}
          >
            <PanelLeft aria-hidden size={16} strokeWidth={1.5} />
          </button>
        </div>
      ) : null}
      {(!strip || (width === 'medium' && folds.over)) && (
        <aside
          aria-label={t('left.label')}
          className={cn('rail relative flex min-h-0 flex-none flex-col bg-rail text-rail-ink', strip && 'absolute inset-y-0 left-11 z-20 shadow-pick')}
          style={{ width: 'var(--next-left-w, 248px)' }}
        >
          {left}
          {!strip && <div {...l.handle} aria-label={t('left.resize')} className="absolute inset-y-0 -right-1 z-10 w-2 cursor-col-resize" />}
        </aside>
      )}
      <main className="flex min-w-0 flex-1 flex-col bg-canvas" aria-label={t('middle.label')}>
        {middle}
      </main>
      {!folds.right && (
        <aside aria-label={t('right.label')} className="relative flex min-h-0 flex-none flex-col border-l border-line bg-surface" style={{ width: 'var(--next-right-w, 420px)' }}>
          <div {...r.handle} aria-label={t('right.resize')} className="absolute inset-y-0 -left-1 z-10 w-2 cursor-col-resize" />
          {right}
        </aside>
      )}
    </div>
  )
}
