// The user's last act on each agent's line, held by the view of the list: its write on its way
// and its refusal, for the line and for the state block of the open output (page.md 5.3).
import { useReducer, useState } from 'react'
import { OneAtATime } from '../api/act'
import type { Agent, Order } from '../api/wire'

const ended = (o: Order) => o.word !== 'not_delivered' && o.word !== 'in_progress'

export class Acted extends OneAtATime {
  /** The user's stops and closes that had ended when the user last acted: no longer the last act's. */
  past: ReadonlySet<string> = new Set()

  /** A new act on the line: how the one before it ended is not said any more. */
  begin(a: Agent) {
    this.past = new Set((a.orders ?? []).filter(ended).map(o => o.id))
    this.error = null
    this.changed()
  }

  /** The page itself does not send the act. */
  refuse(error: unknown) {
    this.error = error
    this.changed()
  }
}

/** The acts of a view, by agent. */
export function useActed(): (agent: string) => Acted {
  const [, redraw] = useReducer((n: number) => n + 1, 0)
  const [held] = useState(() => new Map<string, Acted>())
  return id => {
    if (!held.has(id)) held.set(id, new Acted(redraw))
    return held.get(id)!
  }
}
