// The user's decision on a finding, or their drop of a task, on its way: held three seconds, so
// that it can be taken back, then sent. Of the present page's app/App.tsx and api/actions.ts, as answers.ts is for a gate.
// Kept for the page, by finding or task: closing the panel in those seconds does not stop it.
// So is what the user writes to add to one (Add.tsx).
import { createContext, useEffect, useMemo, useRef, useState } from 'react'
import { Refused, SessionMoved, SignedOut } from '../../api/client'
import { decideFinding, dropTask } from '../../api/conversation'
import type { FindingState } from '../../api/wire'
import type { Local } from '../../attachments/bytes'
import { clean } from '../../chat/compose'
import { HOLD_MS } from './answers'

export const DECISIONS = { accept: 'accepted', revise: 'revised', reject: 'rejected', defer: 'deferred' } as const satisfies Record<string, FindingState>
export type Decision = keyof typeof DECISIONS

/** The note as it is sent: "Revise" needs one of this, not of what is only typed. */
export const written = (note: string | undefined) => clean(note ?? '').trim()

/** `at`: when the finding was decided as it stood, so the read that has this decision is known. */
export interface Made { decision: Decision | 'drop'; note: string; at?: string; step: 'pending' | 'sending' | 'recorded' | 'failed'; error?: unknown }

/** What the user writes to add to a task or a finding. */
export interface Adding { text: string; files: Local[] }

export interface Decisions {
  notes: Map<string, string>
  adds: Map<string, Adding>
  made: Record<string, Made>
  decide(finding: string, decision: Decision, at?: string): void
  /** The task is no longer needed; its note is why. */
  drop(task: string): void
  undo(id: string): void
}

export const DecisionsContext = createContext<Decisions | null>(null)

/** Whether a failure says that nothing was written. */
export const refused = (e: unknown) => (e instanceof Refused && e.status < 500) || e instanceof SignedOut || e instanceof SessionMoved

export function useDecisions(): Decisions {
  const [made, setMade] = useState<Decisions['made']>({})
  const [notes] = useState(() => new Map<string, string>())
  const [adds] = useState(() => new Map<string, Adding>())
  const held = useRef(new Map<string, ReturnType<typeof setTimeout> | null>())
  useEffect(() => {
    const all = held.current
    return () => all.forEach(timer => timer && clearTimeout(timer))
  }, [])
  const acts = useMemo(() => {
    const hold = (id: string, decision: Made['decision'], at: string | undefined, write: (note: string) => Promise<unknown>) => {
      if (held.current.has(id)) return
      // What was written stays until the service has it: taken back or refused, it is there again.
      const note = written(notes.get(id))
      const step = (step: Made['step'], error?: unknown) => {
        if (step === 'recorded' || step === 'failed') held.current.delete(id)
        setMade(all => ({ ...all, [id]: { decision, note, at, step, error } }))
      }
      const send = async () => {
        held.current.set(id, null)
        step('sending')
        try {
          await write(note)
          notes.delete(id)
          step('recorded')
        } catch (error) {
          console.warn(error)
          step('failed', error)
        }
      }
      held.current.set(id, setTimeout(() => void send(), HOLD_MS))
      step('pending')
    }
    return {
      decide: (finding: string, decision: Decision, at?: string) => hold(finding, decision, at, note => decideFinding(finding, { decision: DECISIONS[decision], note: note || null })),
      drop: (task: string) => hold(task, 'drop', undefined, reason => dropTask(task, reason)),
      undo(id: string) {
        const timer = held.current.get(id)
        // On its way: too late.
        if (timer === null) return
        clearTimeout(timer)
        held.current.delete(id)
        setMade(all => { const { [id]: _gone, ...rest } = all; return rest })
      },
    }
  }, [notes])
  return useMemo(() => ({ notes, adds, made, ...acts }), [notes, adds, made, acts])
}
