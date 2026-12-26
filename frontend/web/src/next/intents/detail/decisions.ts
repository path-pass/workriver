// The user's decision on a finding on its way: held three seconds, so that it can be taken back,
// then sent. Of the present page's app/App.tsx and api/actions.ts, as answers.ts is for a gate.
// Kept for the page, by finding: closing the panel in those seconds does not stop it.
import { createContext, useEffect, useMemo, useRef, useState } from 'react'
import { Refused, SessionMoved, SignedOut } from '../../api/client'
import { decideFinding } from '../../api/conversation'
import type { FindingState } from '../../api/wire'
import { clean } from '../../chat/compose'
import { HOLD_MS } from './answers'

// No "defer" of the user's yet: a finding put off is listed nowhere until the to-dos hold it.
export const DECISIONS = { accept: 'accepted', revise: 'revised', reject: 'rejected' } as const satisfies Record<string, FindingState>
export type Decision = keyof typeof DECISIONS

/** The note as it is sent: "Revise" needs one of this, not of what is only typed. */
export const written = (note: string | undefined) => clean(note ?? '').trim()

/** `at`: when the finding was decided as it stood, so the read that has this decision is known. */
export interface Made { decision: Decision; note: string; at?: string; step: 'pending' | 'sending' | 'recorded' | 'failed'; error?: unknown }

export interface Decisions {
  notes: Map<string, string>
  made: Record<string, Made>
  decide(finding: string, decision: Decision, at?: string): void
  undo(finding: string): void
}

export const DecisionsContext = createContext<Decisions | null>(null)

/** Whether a failure says that nothing was written. */
export const refused = (e: unknown) => (e instanceof Refused && e.status < 500) || e instanceof SignedOut || e instanceof SessionMoved

export function useDecisions(): Decisions {
  const [made, setMade] = useState<Decisions['made']>({})
  const [notes] = useState(() => new Map<string, string>())
  const held = useRef(new Map<string, ReturnType<typeof setTimeout> | null>())
  useEffect(() => {
    const all = held.current
    return () => all.forEach(timer => timer && clearTimeout(timer))
  }, [])
  const acts = useMemo(() => ({
    decide(finding: string, decision: Decision, at?: string) {
      if (held.current.has(finding)) return
      // What was written stays until the service has it: taken back or refused, it is there again.
      const note = written(notes.get(finding))
      const step = (step: Made['step'], error?: unknown) => {
        if (step === 'recorded' || step === 'failed') held.current.delete(finding)
        setMade(all => ({ ...all, [finding]: { decision, note, at, step, error } }))
      }
      const send = async () => {
        held.current.set(finding, null)
        step('sending')
        try {
          await decideFinding(finding, { decision: DECISIONS[decision], note: note || null })
          notes.delete(finding)
          step('recorded')
        } catch (error) {
          console.warn(error)
          step('failed', error)
        }
      }
      held.current.set(finding, setTimeout(() => void send(), HOLD_MS))
      step('pending')
    },
    undo(finding: string) {
      const timer = held.current.get(finding)
      if (!timer) return
      clearTimeout(timer)
      held.current.delete(finding)
      setMade(all => { const { [finding]: _gone, ...rest } = all; return rest })
    },
  }), [notes])
  return useMemo(() => ({ notes, made, ...acts }), [notes, made, acts])
}
