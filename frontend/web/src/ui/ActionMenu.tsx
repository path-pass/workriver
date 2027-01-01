// The menu of a thing's actions behind its "⋯" (an intent, a to-do, a machine, a file). While
// it is open it keeps the items it opened with, whatever the page reads meanwhile, so the act
// aimed at is the act done. One the service no longer allows is sent all the same, and its
// refusal shown where the caller shows it.
import { createContext, useContext, useState, type ReactElement, type ReactNode } from 'react'
import { Popover as Primitive } from 'radix-ui'
import { cn } from '@/lib/utils'
import { Popover, PopoverContent, PopoverTrigger } from './primitives/popover'

/** Whether a write of the thing is on its way: live, also in a menu that keeps its items. */
const Busy = createContext(false)

/**
 * `items`: what the menu offers now, or null for nothing: then there is no menu, unless it is
 * open. They are held as drawn when it opened, so an item's act names its target by itself, and
 * what of it is live comes from `busy`.
 */
export function ActionMenu({ trigger, items, busy = false, align, className }: { trigger: ReactElement; items: ReactNode; busy?: boolean; align: 'start' | 'end'; className: string }) {
  const [held, setHeld] = useState<ReactNode>(null)
  const open = held !== null
  if (!open && items === null) return null
  return (
    <Popover open={open} onOpenChange={o => setHeld(o ? items : null)}>
      <PopoverTrigger asChild>{trigger}</PopoverTrigger>
      <PopoverContent align={align} className={cn('flex flex-col p-1', className)}>
        <Busy value={busy}>{held ?? items}</Busy>
      </PopoverContent>
    </Popover>
  )
}

/** One action of the menu: it is done, and the menu closes. One that `writes` waits for the write on its way. */
export function ActionItem({ children, writes = false, onAct }: { children: ReactNode; writes?: boolean; onAct: () => void }) {
  const busy = useContext(Busy)
  return (
    <Primitive.Close asChild>
      <button type="button" disabled={writes && busy} className="rounded-sm px-2 py-1.5 text-left hover:bg-sunken disabled:opacity-50" onClick={onAct}>
        {children}
      </button>
    </Primitive.Close>
  )
}
