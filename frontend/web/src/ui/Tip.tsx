// A tooltip on any control. A text given as a string is drawn visible (another's name in it
// shows its controls and invisible characters); an element draws its own; null: none now, the
// control being the same element with and without one.
import { type ReactElement, type ReactNode } from 'react'
import { visible } from '@/content/visible'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/ui/primitives/tooltip'

export function Tip({ text, children }: { text: ReactNode; children: ReactElement }) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>{children}</TooltipTrigger>
      {text !== null && <TooltipContent className="wrap-anywhere">{typeof text === 'string' ? visible(text) : text}</TooltipContent>}
    </Tooltip>
  )
}
