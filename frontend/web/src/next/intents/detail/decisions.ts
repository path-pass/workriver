// The user's decision on a finding, or their drop of a task, on its way: held three seconds, so
// that it can be taken back, then sent. Of the present page's app/App.tsx and api/actions.ts, as answers.ts is for a gate.
// Kept for the page, by finding or task: closing the panel in those seconds does not stop it.
// So is what the user writes to add to one, its sending and what came of that (Add.tsx).
import { createContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { notRead, Refused, SessionMoved, SignedOut } from '../../api/client'
import { addToFinding, addToTask, decideFinding, dropTask } from '../../api/conversation'
import type { FindingState } from '../../api/wire'
import type { Local } from '../../attachments/bytes'
import { written } from '../../chat/compose'
import { HOLD_MS } from './answers'
import type { Finding } from './types'

export const DECISIONS = { accept: 'accepted', revise: 'revised', reject: 'rejected', defer: 'deferred' } as const satisfies Record<string, FindingState>
export type Decision = keyof typeof DECISIONS

/** `replaced`: never sent, for its finding was replaced in those seconds. `at`: when the finding was decided as it stood, so the read that has this decision is known. */
export interface Made { decision: Decision | 'drop'; note: string; /** The intent of a task dropped. */ intent?: string; at?: string; step: 'pending' | 'sending' | 'recorded' | 'failed' | 'replaced'; error?: unknown }

/** What the user writes to add to a task or a finding. */
export interface Adding { text: string; files: Local[] }

/** An addition from its press on. While it is `sending` its draft does not change; `note`: the addition's id, when the answer has it. */
export type Sending = { step: 'sending' } | { step: 'recorded'; note?: string } | { step: 'failed'; error: unknown }

/** A finding as its review's panel last read it, and when that review's delivery was last corrected then. */
export interface Drawn { amended?: string; f: Finding }

export interface Decisions {
  /** By task and finding: those a panel draws now, and past that those the user has something at (`touched`). */
  drawn: Map<string, Map<string, Drawn>>
  notes: Map<string, string>
  adds: Map<string, Adding>
  adding: Record<string, Sending>
  made: Record<string, Made>
  decide(finding: string, decision: Decision, at?: string): void
  /** The task is no longer needed; its note is why. */
  drop(task: string, intent: string): void
  undo(id: string): void
  /** Its finding was replaced: a decision in its seconds is not sent, and stays to be seen. */
  retire(finding: string): void
  add(on: 'task' | 'finding', id: string): void
  /** What was written to add to it goes, with a failure to send it; not while it is on its way. An earlier addition that was recorded is another thing. */
  discard(id: string): void
  /** The addition recorded at `id` was shown: a read has it, or the user put its receipt away. */
  seen(id: string): void
}

export const DecisionsContext = createContext<Decisions | null>(null)

/** Whether a failure says that nothing was written. */
export const refused = (e: unknown) => (e instanceof Refused && e.status < 500) || e instanceof SignedOut || e instanceof SessionMoved

export const drafted = (a: Adding | undefined) => a !== undefined && (!!written(a.text) || a.files.length > 0)

/**
 * Whether something of the user's is at the finding `id` that they were not told the end of: a
 * text, a decision on its way or not taken, an addition not shown yet.
 */
export const touched = ({ notes, adds, adding, made }: Pick<Decisions, 'notes' | 'adds' | 'adding' | 'made'>, id: string): boolean =>
  !!written(notes.get(id)) || drafted(adds.get(id)) || adding[id] !== undefined || (made[id] !== undefined && made[id].step !== 'recorded')

/** A finding nobody draws any more is kept only while something of the user's is at it. */
export function release(d: Pick<Decisions, 'drawn' | 'notes' | 'adds' | 'adding' | 'made'>, task: string, id: string) {
  const of = d.drawn.get(task)
  if (!of || touched(d, id)) return
  of.delete(id)
  if (!of.size) d.drawn.delete(task)
}

export function useDecisions(): Decisions {
  const [made, setMade] = useState<Decisions['made']>({})
  const [drawn] = useState(() => new Map<string, Map<string, Drawn>>())
  const [notes] = useState(() => new Map<string, string>())
  const [adds] = useState(() => new Map<string, Adding>())
  const [adding, setAdding] = useState<Decisions['adding']>({})
  // An act that ended with its panel closed leaves nothing; a row drawn now says itself again after this.
  useLayoutEffect(() => { for (const [task, of] of drawn) for (const id of [...of.keys()]) release({ drawn, notes, adds, adding, made }, task, id) }, [drawn, notes, adds, adding, made])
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
      retire(id: string) {
        const timer = held.current.get(id)
        if (!timer) return
        clearTimeout(timer)
        held.current.delete(id)
        setMade(all => ({ ...all, [id]: { ...all[id], step: 'replaced' } }))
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
            step({ step: 'recorded', note: (notRead(got) ? got.written : got).note_made as string | undefined })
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
        setAdding(({ [id]: sent, ...rest }) => sent?.step === 'recorded' ? { ...rest, [id]: sent } : rest)
      },
      seen: (id: string) => setAdding(({ [id]: sent, ...rest }) => !sent || sent.step === 'recorded' ? rest : { ...rest, [id]: sent }),
    }
  }, [notes, adds])
  return useMemo(() => ({ drawn, notes, adds, adding, made, ...acts }), [drawn, notes, adds, adding, made, acts])
}
