// A tooltip on any control. A text given as a string is drawn visible (another's name in it
// shows its controls and invisible characters); an element draws its own; null: none now, the
// control being the same element with and without one. `opened`: it opens by itself when this turns
// true, for a reason that comes while the control has the focus already.
import { useState, type ReactElement, type ReactNode } from 'react'
import { visible } from '@/content/visible'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/ui/primitives/tooltip'

export function Tip({ text, opened = false, children }: { text: ReactNode; opened?: boolean; children: ReactElement }) {
  const [open, setOpen] = useState(false)
  const [was, setWas] = useState(false)
  if (opened !== was) {
    setWas(opened)
    if (opened) setOpen(true)
  }
  // Closed without a text, or the control would name a description that is not there.
  if (open && text === null) setOpen(false)
  return (
    <Tooltip open={open && text !== null} onOpenChange={o => setOpen(o && text !== null)}>
      <TooltipTrigger asChild>{children}</TooltipTrigger>
      {text !== null && <TooltipContent className="wrap-anywhere">{typeof text === 'string' ? visible(text) : text}</TooltipContent>}
    </Tooltip>
  )
}
