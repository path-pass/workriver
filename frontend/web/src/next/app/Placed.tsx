// A control with a place of its own (page.md 10): always laid out, so that nothing beside it
// moves when it comes or goes and no other control ever stands there. Not offered, it is not
// drawn and takes no focus and no click; it stays drawn while it is pressed or has the focus, but
// a press that begins then does nothing, so with the focus alone it looks unavailable and says why.
import type { ReactNode } from 'react'
import { Button } from '@/ui/primitives/button'
import { Tip } from '@/ui/Tip'
import { cn } from '@/lib/utils'
import { usePress } from '../lib/press'
import { useAppText } from './text'

/** A quiet control in a line of text. */
export const LINK = 'text-left underline decoration-dotted underline-offset-2'

export function Placed<T>({ name, offered, target, onAct, busy = false, tip, link = false, className, children }: {
  name: string
  offered: boolean
  /** What the act is about, as shown now: a press takes it when it begins (lib/press.ts). */
  target: T
  onAct: (target: T) => void
  /** Its write is on its way: a press does nothing, and it keeps the focus. */
  busy?: boolean
  /** Its hint, null for none now. */
  tip?: ReactNode
  /** Drawn as a link in a text, not as a button. */
  link?: boolean
  className?: string
  children: ReactNode
}) {
  const press = usePress(target, offered && !busy, t => !busy && onAct(t))
  const { t } = useAppText()
  const drawn = offered || press.held || press.focused
  // There for its focus alone: not on its way, and not a press that will still be done.
  const unavailable = drawn && !offered && !press.held && !busy
  const props = {
    type: 'button' as const,
    'data-place': name,
    'data-act': drawn ? name : undefined,
    'aria-disabled': busy || unavailable || undefined,
    'data-unavailable': unavailable ? '' : undefined,
    className: cn(link ? LINK : 'transition-colors', busy && 'opacity-50', !drawn && 'invisible', className, unavailable && 'cursor-not-allowed border-dashed text-ink-2 line-through'),
    ...press.handlers,
    children,
  }
  const button = link ? <button {...props} /> : <Button variant="outline" size="xs" {...props} />
  return <Tip text={unavailable ? t('unavailable') : drawn ? (tip ?? null) : null} opened={unavailable && press.byKey}>{button}</Tip>
}

/**
 * "list changed (2): redraw": the one way a list that keeps its rows (lib/kept.ts) takes what
 * the page has read since. `count`: how many rows would come, go or change group; 0: only
 * their order is another; null: nothing changed. One width whatever it says. The focus goes on to the
 * list.
 */
export function Redraw({ count, onAct }: { count: number | null; onAct: () => void }) {
  const { t } = useAppText()
  return (
    <Placed name="redraw" link offered={count !== null} target={null} onAct={onAct} className="w-54 flex-none text-right text-xs text-ink tabular-nums">
      {count ? t('listChanged', { count }) : t('listReordered')}
    </Placed>
  )
}
