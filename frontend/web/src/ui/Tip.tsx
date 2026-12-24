// A tooltip on any control. A text given as a string is drawn visible (another's name in it
// shows its controls and invisible characters); an element draws its own; null: none now, the
// control being the same element with and without one.
import { useState, type ReactElement, type ReactNode } from 'react'
import { visible } from '@/content/visible'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/ui/primitives/tooltip'

export function Tip({ text, children }: { text: ReactNode; children: ReactElement }) {
  const [open, setOpen] = useState(false)
  // Closed without a text, or the control would name a description that is not there.
  if (open && text === null) setOpen(false)
  return (
    <Tooltip open={open && text !== null} onOpenChange={o => setOpen(o && text !== null)}>
      <TooltipTrigger asChild>{children}</TooltipTrigger>
      {text !== null && <TooltipContent className="wrap-anywhere">{typeof text === 'string' ? visible(text) : text}</TooltipContent>}
    </Tooltip>
  )
}
