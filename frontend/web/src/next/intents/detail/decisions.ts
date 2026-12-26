// The user's decision on a finding, or their drop of a task, on its way: held three seconds, so
// that it can be taken back, then sent. Of the present page's app/App.tsx and api/actions.ts, as answers.ts is for a gate.
// Kept for the page, by finding or task: closing the panel in those seconds does not stop it.
// So is what the user writes to add to one, its sending and what came of that (Add.tsx).
import { createContext, useEffect, useMemo, useRef, useState } from 'react'
import { notRead, Refused, SessionMoved, SignedOut } from '../../api/client'
import { addToFinding, addToTask, decideFinding, dropTask } from '../../api/conversation'
import type { FindingState } from '../../api/wire'
import type { Local } from '../../attachments/bytes'
import { clean } from '../../chat/compose'
import { HOLD_MS } from './answers'

export const DECISIONS = { accept: 'accepted', revise: 'revised', reject: 'rejected', defer: 'deferred' } as const satisfies Record<string, FindingState>
export type Decision = keyof typeof DECISIONS

/** The note as it is sent: "Revise" needs one of this, not of what is only typed. */
export const written = (note: string | undefined) => clean(note ?? '').trim()

/** `at`: when the finding was decided as it stood, so the read that has this decision is known. */
export interface Made { decision: Decision | 'drop'; note: string; /** The intent of a task dropped. */ intent?: string; at?: string; step: 'pending' | 'sending' | 'recorded' | 'failed'; error?: unknown }

/** What the user writes to add to a task or a finding. */
export interface Adding { text: string; files: Local[] }

/** An addition from its press on. While it is `sending` its draft does not change; `note`: the addition's id, when the answer has it. */
export type Sending = { step: 'sending' } | { step: 'recorded'; note?: string } | { step: 'failed'; error: unknown }

export interface Decisions {
  notes: Map<string, string>
  adds: Map<string, Adding>
  adding: Record<string, Sending>
  made: Record<string, Made>
  decide(finding: string, decision: Decision, at?: string): void
  /** The task is no longer needed; its note is why. */
  drop(task: string, intent: string): void
  undo(id: string): void
  add(on: 'task' | 'finding', id: string): void
  /** What was written to add to it goes, with what came of it; not while it is on its way. */
  discard(id: string): void
}

export const DecisionsContext = createContext<Decisions | null>(null)

/** Whether a failure says that nothing was written. */
export const refused = (e: unknown) => (e instanceof Refused && e.status < 500) || e instanceof SignedOut || e instanceof SessionMoved

export function useDecisions(): Decisions {
  const [made, setMade] = useState<Decisions['made']>({})
  const [notes] = useState(() => new Map<string, string>())
  const [adds] = useState(() => new Map<string, Adding>())
  const [adding, setAdding] = useState<Decisions['adding']>({})
  const sending = useRef(new Set<string>())
  const held = useRef(new Map<string, ReturnType<typeof setTimeout> | null>())
  useEffect(() => {
    const all = held.current
    return () => all.forEach(timer => timer && clearTimeout(timer))
  }, [])
  const acts = useMemo(() => {
    const hold = (id: string, decision: Made['decision'], { at, intent }: Pick<Made, 'at' | 'intent'>, write: (note: string) => Promise<unknown>) => {
      if (held.current.has(id)) return
      // What was written stays until the service has it: taken back or refused, it is there again.
      const note = written(notes.get(id))
      const step = (step: Made['step'], error?: unknown) => {
        if (step === 'recorded' || step === 'failed') held.current.delete(id)
        setMade(all => ({ ...all, [id]: { decision, note, intent, at, step, error } }))
      }
      const send = async () => {
        held.current.set(id, null)
        step('sending')
        try {
          await write(note)
          if (written(notes.get(id)) === note) notes.delete(id)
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
      decide: (finding: string, decision: Decision, at?: string) => hold(finding, decision, { at }, note => decideFinding(finding, { decision: DECISIONS[decision], note: note || null })),
      drop: (task: string, intent: string) => hold(task, 'drop', { intent }, reason => dropTask(task, reason)),
      undo(id: string) {
        const timer = held.current.get(id)
        // On its way: too late.
        if (timer === null) return
        clearTimeout(timer)
        held.current.delete(id)
        setMade(all => { const { [id]: _gone, ...rest } = all; return rest })
      },
      add(on: 'task' | 'finding', id: string) {
        const draft = adds.get(id)
        if (!draft || sending.current.has(id)) return
        const step = (step: Sending) => {
          if (step.step !== 'sending') sending.current.delete(id)
          setAdding(all => ({ ...all, [id]: step }))
        }
        const send = async () => {
          try {
            const got = await (on === 'task' ? addToTask : addToFinding)(id, draft.text, draft.files.map(f => f.file))
            if (adds.get(id) === draft) adds.delete(id)
            step({ step: 'recorded', note: notRead(got) ? undefined : got.note_made })
          } catch (error) {
            console.warn(error)
            step({ step: 'failed', error })
          }
        }
        sending.current.add(id)
        step({ step: 'sending' })
        void send()
      },
      discard(id: string) {
        if (sending.current.has(id)) return
        adds.delete(id)
        setAdding(all => { const { [id]: _gone, ...rest } = all; return rest })
      },
    }
  }, [notes, adds])
  return useMemo(() => ({ notes, adds, adding, made, ...acts }), [notes, adds, adding, made, acts])
}
