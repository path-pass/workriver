// The diff of a reading (page.md 5.2), as one windowed list of rows (react-virtuoso, as the
// conversation and an output are): each file's head, a mode it changed or why it has no lines,
// its hunks' heads and lines with both numbers. **Every row is one line of text of one height
// (`ROW_PX`), never wrapped**: a long line scrolls the list sideways, the list as wide as its
// widest line. So the height is known, not guessed: `fixedItemHeight`, no measuring and no
// `defaultItemHeight`. The next page is read when the list nears its end. Every text of the
// repository is another's: drawn through `visible`, as text nodes.
import { forwardRef, memo, type CSSProperties } from 'react'
import { Virtuoso, type VirtuosoHandle } from 'react-virtuoso'
import { cn } from '@/lib/utils'
import { visible } from '@/content/visible'
import { Button } from '@/ui/primitives/button'
import { useRefusalWords } from '../app/frames'
import { MARK_TONE, TINT } from '../lib/diffTone'
import type { FilePatch } from '../api/types'
import type { ReadingState } from './reading'
import { TAB, widest, type Row } from './rows'
import { useCodeText } from './text'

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

const FileHead = memo(function FileHead({ f }: { f: FilePatch }) {
  const { t, num } = useCodeText()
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
    </div>
  )
})

function RowView({ row, files }: { row: Row; files: readonly FilePatch[] }) {
  const { t } = useCodeText()
  switch (row.kind) {
    case 'file':
      return (
        <div className="h-full border-t border-line bg-sunken text-xs">
          <FileHead f={files[row.file]!} />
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
        <p className={cn('flex font-mono text-xs whitespace-pre', TINT[row.type])} data-line={row.type}>
          <span className="w-[calc(var(--ln)+1ch)] flex-none pr-[1ch] text-right text-ink-2 select-none">{row.old ?? ''}</span>
          <span className="w-[calc(var(--ln)+1ch)] flex-none pr-[1ch] text-right text-ink-2 select-none">{row.new ?? ''}</span>
          <span className={cn('w-[2ch] flex-none select-none', MARK_TONE[row.type])}>{MARK[row.type]}</span>
          <span>{visible(row.text)}</span>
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

export const DiffList = forwardRef<VirtuosoHandle, { state: ReadingState & { more: () => void } }>(function DiffList({ state }, ref) {
  const { t } = useCodeText()
  const r = state.reading!
  const width = `calc(${widest(r.rows)}ch + ${digits(r.rows)}ch * 2 + 5ch)`
  return (
    <div className="min-h-0 min-w-0 flex-1" style={{ '--ln': `${digits(r.rows)}ch`, '--w': width, tabSize: TAB } as CSSProperties} data-diff-list="" data-rows={r.rows.length} role="region" aria-label={t('tree.label')}>
      <Virtuoso
        ref={ref}
        style={{ height: '100%' }}
        data={r.rows}
        fixedItemHeight={ROW_PX}
        computeItemKey={(k, row) => `${row.file}:${row.kind}:${k}`}
        endReached={() => state.more()}
        itemContent={(_, row) => (
          <div className="h-5 min-w-[max(100%,var(--w))] leading-5">
            <RowView row={row} files={r.files} />
          </div>
        )}
        context={state}
        components={PARTS}
      />
    </div>
  )
})
