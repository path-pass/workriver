// The diff of a reading (page.md 5.2), as one windowed list of rows (react-virtuoso, as the
// conversation and an output are): each file's head, a mode it changed or why it has no lines,
// its hunks' heads and lines with both numbers, and between them the lines not shown, which
// "show" reveals (expand.ts). **Every row is one line of text of one height
// (`ROW_PX`), never wrapped**: a long line scrolls the list sideways, the list as wide as its
// widest line. So the height is known, not guessed: `fixedItemHeight`, no measuring and no
// `defaultItemHeight`. The next page is read when the list nears its end. Every text of the
// repository is another's: drawn through `visible`, as text nodes.
//
// By the keyboard (13: every action is a named button): a line's numbers are a button, and the
// diff is one tab stop among them (the last one moved to, else the first line shown); the
// arrows move between lines, Enter or Space picks, Shift with either extends, Esc clears, and
// the pick's buttons are the next tab stops after its last line's.
import { memo, useEffect, useMemo, useRef, useState, type CSSProperties, type KeyboardEvent } from 'react'
import { Virtuoso, type VirtuosoHandle } from 'react-virtuoso'
import { ChevronDown, ChevronUp } from 'lucide-react'
import { cn } from '@/lib/utils'
import { visible } from '@/content/visible'
import { Button } from '@/ui/primitives/button'
import { CopyButton } from '@/ui/CopyButton'
import { useRefusalWords } from '../app/frames'
import { useOpenBox } from '../chat/openBox'
import { MARK_TONE, TINT, WORD_TONE } from '../lib/diffTone'
import type { FilePatch } from '../api/types'
import type { ReadingState } from './reading'
import { LONG_GAP, STEP, type Expand } from './expand'
import { linesText } from './pick'
import { usePick } from './picking'
import { lineKey, TAB, widest, type LineType, type Row } from './rows'
import { useCodeText } from './text'
import { marks, type Words } from './words'
import { colourer, colouredBy, colourLines, MOST_STEPS, numbers, pieces, type Colourer, type Span } from './colour'
import type { FileView } from './rows'

/** One row's height: one line of 12 px monospace at a line height of 20 px. */
export const ROW_PX = 20

const STATUS_TONE: Record<string, string> = { A: 'text-[color:var(--add)]', D: 'text-[color:var(--del)]' }
const MARK = { insert: '+', delete: '-', context: ' ' } as const

/** How many digits the widest line number has, so the gutters fit it. */
function digits(rows: readonly Row[]): number {
  let most = 0
  for (const r of rows) if (r.kind === 'line') most = Math.max(most, r.old ?? 0, r.new ?? 0)
  return Math.max(3, String(most).length)
}

/** A file's head: its state, its path, its counts; for a file changed in place, "changes | whole file". */
export function FileHead({ f, file, code }: { f: FilePatch; file: number; code: Expand }) {
  const { t, num } = useCodeText()
  const gaps = code.views[file]!.gaps
  const whole = code.shown[file]?.whole ?? false
  const known = ['A', 'M', 'D', 'T'].includes(f.status)
  return (
    <div className="sticky left-0 flex h-full w-fit max-w-full items-center gap-2 px-2" data-diff-file={f.path}>
      <span className={cn('flex-none text-[11px]', STATUS_TONE[f.status] ?? 'text-ink-2')}>{known ? t(`status.${f.status}` as never) : f.status}</span>
      <span className="min-w-0 truncate font-mono text-ink">{visible(f.path)}</span>
      {!f.omitted && (f.add > 0 || f.del > 0) && (
        <span className="flex-none font-mono tabular-nums">
          <span className="text-[color:var(--add)]">+{num(f.add)}</span> <span className="text-[color:var(--del)]">−{num(f.del)}</span>
        </span>
      )}
      {gaps && (
        <span className="flex flex-none items-center gap-0.5" role="group" aria-label={t('view')}>
          {([false, true] as const).map(on => (
            <Button key={String(on)} variant="ghost" size="xs" className="h-4 rounded-sm px-1 aria-pressed:bg-surface aria-pressed:text-ink" aria-pressed={whole === on} onClick={() => code.whole(file, on)} data-whole={on}>
              {t(on ? 'wholeFile' : 'changes')}
            </Button>
          ))}
        </span>
      )}
    </div>
  )
}

/** Lines not shown: how many, and "show" (and "show 20" from either end of a long gap); or the whole file on its way, failed, or too large. */
function GapRow({ row, code, shown }: { row: Extract<Row, { kind: 'gap' }>; code: Expand; shown: () => void }) {
  const { t, num } = useCodeText()
  const words = useRefusalWords()
  const read = code.wholes[row.file]
  const band = 'sticky left-0 flex h-full w-fit items-center gap-2 pl-[calc(var(--ln)*2+3ch)] pr-2 text-xs text-ink-2'
  if (read?.state === 'failed')
    return (
      <div role="alert" className={band} data-gap={row.gap}>
        <span>{words(read.error)}</span>
        <Button size="xs" variant="outline" className="h-4 px-1" onClick={() => code.retry(row.file)}>{t('readAgain')}</Button>
      </div>
    )
  if (read?.state === 'reading') return <p className={band} data-gap={row.gap}>{t('readingWhole')}</p>
  if (read?.state === 'read' && read.whole === null) return <p className={band} data-gap={row.gap}>{t('tooLarge')}</p>
  const go = (how: 'all' | 'top' | 'bottom') => () => {
    if (how === 'all') shown()
    code.show(row.file, row.gap, how)
  }
  return (
    <p className={band} data-gap={row.gap} data-hidden={row.hidden ?? undefined}>
      <span>{row.hidden === null ? t('gapBelow') : t('gap', { count: row.hidden })}</span>
      <span aria-hidden>·</span>
      <Button variant="ghost" size="xs" className="h-4 rounded-sm px-1" onClick={go('all')} data-show="all">{t('show')}</Button>
      {row.hidden !== null && row.hidden > LONG_GAP && (
        <>
          <Button variant="ghost" size="xs" className="h-4 rounded-sm px-1" aria-label={t('showDown')} onClick={go('top')} data-show="top">
            <ChevronDown aria-hidden size={12} />
            {num(STEP)}
          </Button>
          <Button variant="ghost" size="xs" className="h-4 rounded-sm px-1" aria-label={t('showUp')} onClick={go('bottom')} data-show="bottom">
            <ChevronUp aria-hidden size={12} />
            {num(STEP)}
          </Button>
        </>
      )}
    </p>
  )
}

/** A line's code, coloured; in a removed or added line paired with another, the words that differ marked. */
const LineText = memo(function LineText({ words, type, text, pair, spans }: { words: Words; type: LineType; text: string; pair?: string; spans?: Span[] }) {
  const cut = useMemo(() => {
    const parts = type === 'context' || pair === undefined ? null : marks(words, type, text, pair)
    if (parts === null && spans === undefined) return null
    const marked: { from: number; to: number }[] = []
    let at = 0
    for (const p of parts ?? []) {
      if (p.marked) marked.push({ from: at, to: at + p.text.length })
      at += p.text.length
    }
    return pieces(text, spans, marked)
  }, [words, type, text, pair, spans])
  if (cut === null) return <span>{visible(text)}</span>
  return (
    <span>
      {cut.map((p, k) =>
        p.cls || p.marked ? (
          <span key={k} className={cn(p.cls, p.marked && cn('rounded-[2px]', WORD_TONE[type as 'insert' | 'delete']))} data-word={p.marked || undefined}>
            {visible(p.text)}
          </span>
        ) : (
          visible(p.text)
        ),
      )}
    </span>
  )
})

/**
 * The colours of each file read, by its lines' numbers, once its extension's colourer is loaded
 * (each loaded when a file of it is first read): a file read whole is coloured whole, any other
 * hunk by hunk. Kept per file as it is shown (its hunks, or its whole), worked out when it is
 * first drawn.
 */
function useColours(files: readonly FilePatch[], views: readonly FileView[], wholes: Expand['wholes']) {
  const [ready, setReady] = useState<Record<string, Colourer>>({})
  const wanted = [...new Set(files.map(f => colouredBy(f.path)).filter(e => e !== null))].sort().join(' ')
  useEffect(() => {
    let alive = true
    for (const ext of wanted ? wanted.split(' ') : []) void colourer(ext).then(c => alive && setReady(r => (r[ext] ? r : { ...r, [ext]: c })))
    return () => {
      alive = false
    }
  }, [wanted])
  const kept = useRef(new WeakMap<object, Map<string, Span[]>>())
  return (file: number): Map<string, Span[]> | undefined => {
    const ext = colouredBy(files[file]!.path)
    const colour = ext === null ? undefined : ready[ext]
    if (!colour) return undefined
    const w = wholes[file]
    const whole = w?.state === 'read' ? w.whole : null
    const of: object = whole ?? views[file]!
    let m = kept.current.get(of)
    if (!m) {
      const budget = { steps: MOST_STEPS }
      m = whole ? colourLines(colour, whole.lines, budget) : views[file]!.hunks.reduce((into, h) => colourLines(colour, h.lines, budget, into), new Map<string, Span[]>())
      kept.current.set(of, m)
    }
    return m
  }
}

/** The pick's two buttons, at the right end of its last line, kept in view when the diff scrolls sideways. */
function PickActions({ text, done }: { text: string; done: () => void }) {
  const { t } = useCodeText()
  const add = useOpenBox()
  return (
    <span className="sticky right-1 ml-auto flex flex-none items-center gap-1 rounded-sm border border-line bg-surface px-0.5 font-sans shadow-sm" data-pick-actions="" role="group" aria-label={t('picked')}>
      {add && (
        <Button variant="ghost" size="xs" className="h-4 rounded-sm px-1" onClick={() => (add(text), done())}>
          {t('addToMessage')}
        </Button>
      )}
      <CopyButton text={text} label={t('copy')} />
    </span>
  )
}

interface Picking {
  picked: boolean
  /** This line's numbers are the diff's tab stop. */
  tab: boolean
  key: (e: KeyboardEvent) => void
  /** Takes the focus when the keyboard moved to this line. */
  focus: (el: HTMLButtonElement | null) => void
  /** The pick's text, on its last line alone. */
  actions?: string
  down: (shift: boolean) => void
  over: () => void
  done: () => void
}

function RowView({ row, files, code, words, colours, picking, shown }: { row: Row; files: readonly FilePatch[]; code: Expand; words: Words; colours: (file: number) => Map<string, Span[]> | undefined; picking: Picking; shown: () => void }) {
  const { t } = useCodeText()
  switch (row.kind) {
    case 'file':
      return (
        <div className="h-full border-t border-line bg-sunken text-xs">
          <FileHead f={files[row.file]!} file={row.file} code={code} />
        </div>
      )
    case 'gap':
      return (
        <div className="h-full bg-sunken/40">
          <GapRow row={row} code={code} shown={shown} />
        </div>
      )
    case 'mode':
      return <p className="sticky left-0 w-fit px-2 text-xs text-ink-2">{t('mode', { from: row.from, to: row.to })}</p>
    case 'note':
      return <p className="sticky left-0 w-fit px-2 text-xs text-ink-2 italic" data-note={row.note}>{t(`note.${row.note}`)}</p>
    case 'hunk':
      return <p className="bg-sunken/60 pl-[calc(var(--ln)*2+3ch)] font-mono text-xs whitespace-pre text-ink-2">{visible(row.text)}</p>
    case 'line':
      return (
        <p
          className={cn('flex h-full font-mono text-xs whitespace-pre', TINT[row.type], picking.picked && 'shadow-[inset_3px_0_0_var(--mark)]')}
          data-line={row.type}
          data-picked={picking.picked || undefined}
          onMouseEnter={picking.over}
        >
          <button
            type="button"
            ref={picking.focus}
            tabIndex={picking.tab ? 0 : -1}
            aria-pressed={picking.picked}
            aria-label={row.new === null ? t('pickRemoved', { n: row.old! }) : t('pickLine', { n: row.new })}
            className="flex flex-none cursor-pointer select-none focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-[var(--ring)]"
            data-gutter=""
            onKeyDown={picking.key}
            onMouseDown={e => {
              if (e.button !== 0) return
              e.preventDefault()
              picking.down(e.shiftKey)
            }}
          >
            <span className="w-[calc(var(--ln)+1ch)] pr-[1ch] text-right text-ink-2">{row.old ?? ''}</span>
            <span className="w-[calc(var(--ln)+1ch)] pr-[1ch] text-right text-ink-2">{row.new ?? ''}</span>
            <span className={cn('w-[2ch]', MARK_TONE[row.type])}>{MARK[row.type]}</span>
          </button>
          <LineText words={words} type={row.type} text={row.text} pair={row.pair} spans={colours(row.file)?.get(numbers(row))} />
          {picking.actions !== undefined && <PickActions text={picking.actions} done={picking.done} />}
        </p>
      )
  }
}

/** The list's foot: the next page being read, or its failure and "try again". */
function Foot({ state }: { state: ReadingState & { more: () => void } }) {
  const { t } = useCodeText()
  const words = useRefusalWords()
  if (state.paging) return <p className="px-2 py-2 text-xs text-ink-2">{t('reading')}</p>
  if (state.moreError !== undefined)
    return (
      <div role="alert" className="flex items-center gap-2 px-2 py-2 text-xs">
        <span>{words(state.moreError)}</span>
        <Button size="xs" variant="outline" onClick={state.more}>{t('readAgain')}</Button>
      </div>
    )
  return null
}

type Context = ReadingState & { more: () => void }
/** The list's parts, made once (react-virtuoso keeps them by identity), given the reading as their context. */
const PARTS = { Footer: ({ context }: { context: Context }) => <Foot state={context} /> }

/**
 * The list of `rows` (the reading's, or one file's alone), starting at row `top`; the next page
 * is read as it nears its end while it shows every file (`paging`).
 */
export function DiffList({ state, code, rows, paging, top = 0 }: { state: ReadingState & { more: () => void }; code: Expand; rows: Row[]; paging: boolean; top?: number }) {
  const { t } = useCodeText()
  const r = state.reading!
  const width = `calc(${widest(rows)}ch + ${digits(rows)}ch * 2 + 5ch)`
  const pick = usePick(rows, r.first)
  const colours = useColours(r.files, r.views, code.wholes)
  const list = useRef<VirtuosoHandle>(null)
  const box = useRef<HTMLDivElement>(null)
  const first = useMemo(() => rows.findIndex(x => x.kind === 'line'), [rows])
  const [stop, setStop] = useState<number | null>(null)
  // A stop whose row is no longer a line (rows shown or hidden above it): the first line is.
  const tab = stop !== null && rows[stop]?.kind === 'line' ? stop : first
  const focusing = useRef<number | null>(null)
  /** The next line from row `k` the way `by` goes, or none. */
  const lineFrom = (k: number, by: 1 | -1) => {
    for (let n = k + by; n >= 0 && n < rows.length; n += by) if (rows[n]!.kind === 'line') return n
    return null
  }
  const key = (k: number) => (e: KeyboardEvent) => {
    if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault()
      pick.at(k, e.shiftKey)
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      const n = lineFrom(k, e.key === 'ArrowDown' ? 1 : -1)
      if (n === null) return
      e.preventDefault()
      if (e.shiftKey) {
        if (!pick.any) pick.at(k, false)
        pick.at(n, true)
      }
      focusing.current = n
      setStop(n)
      list.current?.scrollIntoView({ index: n })
    }
  }
  const words = pick.last === null ? undefined : linesText(r.files[pick.file!]!.path, pick.lines(), t('removed'))
  return (
    <div ref={box} className="min-h-0 min-w-0 flex-1" style={{ '--ln': `${digits(rows)}ch`, '--w': width, tabSize: TAB } as CSSProperties} data-diff-list="" data-rows={rows.length} role="region" aria-label={t('diff')}>
      <Virtuoso
        ref={list}
        style={{ height: '100%' }}
        data={rows}
        fixedItemHeight={ROW_PX}
        initialTopMostItemIndex={{ index: top, align: 'start' }}
        // A line and a gap keep their key when rows are shown around them (a gap's button keeps the focus).
        computeItemKey={(k, row) => (row.kind === 'line' ? `l${lineKey(row)}` : row.kind === 'gap' ? `g${row.file}:${row.gap}` : `${row.file}:${row.kind}:${k}`)}
        endReached={() => paging && state.more()}
        // The tab stop scrolled away while the diff has no focus: the first line shown is it.
        rangeChanged={({ startIndex, endIndex }) => {
          if ((tab >= startIndex && tab <= endIndex) || box.current?.contains(document.activeElement)) return
          const n = rows[startIndex]?.kind === 'line' ? startIndex : lineFrom(startIndex, 1)
          if (n !== null && n <= endIndex) setStop(n)
        }}
        itemContent={(k, row) => (
          <div className="h-5 min-w-[max(100%,var(--w))] leading-5">
            <RowView
              row={row}
              files={r.files}
              code={code}
              words={r.words}
              colours={colours}
              // "Show" all of a gap: its first line takes the focus when it is drawn, as the gap's button goes.
              shown={() => {
                focusing.current = k
                setStop(k)
              }}
              picking={{
                picked: pick.isPicked(k),
                tab: k === tab,
                key: key(k),
                focus: el => {
                  if (el && focusing.current === k) {
                    focusing.current = null
                    el.focus()
                  }
                },
                actions: k === pick.last ? words : undefined,
                down: shift => (setStop(k), pick.down(k, shift)),
                over: () => pick.over(k),
                done: pick.clear,
              }}
            />
          </div>
        )}
        context={state}
        components={PARTS}
      />
    </div>
  )
}
