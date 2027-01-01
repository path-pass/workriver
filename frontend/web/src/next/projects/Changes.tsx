// What a text of the project's rules becomes (project-rules.md 6): every line of both texts, never
// folded or cut, in the code view's colours. Both sides are drawn by visibleStrict: a rule can
// hold a path or a command, and two that differ must not look the same.
import { memo, useMemo } from 'react'
import { diffArrays } from 'diff'
import { visibleStrict } from '@/content/visible'
import { cn } from '@/lib/utils'
import { MARK, MARK_TONE, TINT } from '../lib/diffTone'

/** Further apart than this, the one is drawn whole and then the other: comparing takes the square of it. */
const MOST_EDITS = 2000

/** A text's lines: an empty one has none. */
const linesOf = (text: string) => (text === '' ? [] : text.split('\n'))

export const Changes = memo(function Changes({ from, to }: { from: string; to: string }) {
  const lines = useMemo(() => {
    const [was, now] = [linesOf(from), linesOf(to)]
    const parts = diffArrays(was, now, { maxEditLength: MOST_EDITS }) ?? [{ value: was, removed: true, added: false }, { value: now, removed: false, added: true }]
    return parts.flatMap(p => p.value.map(text => ({ text, type: p.added ? 'insert' : p.removed ? 'delete' : 'context' } as const)))
  }, [from, to])
  return (
    <div className="rounded-sm border border-line py-1 font-mono text-xs leading-5" data-changes="">
      {lines.map((l, k) => (
        <p key={k} className={cn('flex px-2', TINT[l.type])} data-line={l.type}>
          <span className={cn('w-[2ch] flex-none whitespace-pre select-none', MARK_TONE[l.type])}>{MARK[l.type]}</span>
          <span className="min-w-0 flex-1 whitespace-pre-wrap wrap-anywhere">{visibleStrict(l.text)}</span>
        </p>
      ))}
    </div>
  )
})
