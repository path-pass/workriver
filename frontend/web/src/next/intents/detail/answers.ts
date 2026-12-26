// A gate's answer on its way: held three seconds, so that it can be taken back, then sent. Of the
// present page's app/App.tsx (what it holds) and api/actions.ts (the wait, the message). Kept for
// the page, by task: closing the panel in those seconds does not stop it.
import { createContext, useEffect, useMemo, useRef, useState } from 'react'
import * as calls from '../../api/calls'
import { Broken, notRead, Refused, SessionMoved, SignedOut } from '../../api/client'
import { answerGate } from '../../api/conversation'
import type { GateAnswer, GateResult } from '../../api/wire'
import type { Local } from '../../attachments/bytes'
import { clean } from '../../chat/compose'
import type { GateDraft, GateDrafts } from './drafts'

/** How long an answer can be taken back, in ms. */
export const HOLD_MS = 3000
/** How long until a read that got no answer is made again, in ms. */
export const CHECK_MS = 5000

/**
 * pending   held here, and can be taken back
 * sending   gone from here, not answered yet
 * unknown   gone, and no answer came back: it may be recorded, and the gate is read to see
 * recorded  the service has it, accepted or not: `id` is its answer's
 * failed    not recorded, the form is back as it was sent: the service refused it (`error`), or
 *           no answer came back and the gate, read after it, has no record of it (no `error`)
 */
export type Delivery = { step: 'pending' | 'sending' | 'unknown' } | { step: 'recorded'; id: string } | { step: 'failed'; error?: unknown }

/** An answer given in this page; its files until it is recorded or refused. */
export interface Sent {
  result: GateResult
  note: string
  files: Local[]
  at: string
}

type Recorded = Pick<GateAnswer, 'id' | 'progress'>

/** The answer as it was recorded: of an ordinary answer, or of one written whose read after it failed. */
function recordedOf(a: unknown): Recorded {
  const { id, progress } = (a ?? {}) as Partial<Recorded>
  if (typeof id !== 'string' || (progress !== 'confirmed' && progress !== 'not_accepted')) throw new Broken('answer')
  return { id, progress }
}

/** Whether a failure says that nothing was written: a refusal. A fault or no answer does not. */
const refused = (e: unknown) => (e instanceof Refused && e.status < 500) || e instanceof SignedOut || e instanceof SessionMoved

/** What a gate's answer says to the teamlead: the service's own words (work/mod.rs `answer_gate`). */
export const gateMessage = (r: { result: GateResult; note?: string }): string => `The user answered the gate: ${r.result}.${r.note ? `\n\n${r.note}` : ''}`

export interface Answers {
  drafts: GateDrafts
  sent: Record<string, Sent & { delivery: Delivery }>
  /** `known`: the gate's answers as the form saw them, none of which is this one. */
  submit(task: string, draft: GateDraft, known: readonly string[]): void
  undo(task: string): void
  /** The gate no longer waits: what was written for it goes. */
  close(task: string): void
}

export const AnswersContext = createContext<Answers | null>(null)

export function useAnswers(): Answers {
  const [sent, setSent] = useState<Answers['sent']>({})
  const [drafts] = useState<GateDrafts>(() => new Map())
  // The way back of each answer held or being sent: its presence keeps a second one out.
  const cancels = useRef(new Map<string, () => void>())
  useEffect(() => {
    const held = cancels.current
    return () => held.forEach(cancel => cancel())
  }, [])
  const acts = useMemo(() => {
    const drop = (task: string) => setSent(all => { const { [task]: _gone, ...rest } = all; return rest })
    return {
      submit(task: string, draft: GateDraft, known: readonly string[]) {
        if (cancels.current.has(task)) return
        // What was written stays until the service has accepted it: taken back, not taken or
        // refused, the form is there again with all of it.
        const r: Sent = { result: draft.result, note: clean(draft.note ?? '').trim(), files: draft.files, at: new Date().toISOString() }
        let live = true
        let timer: ReturnType<typeof setTimeout>
        cancels.current.set(task, () => { live = false; clearTimeout(timer) })
        const step = (delivery: Delivery) => {
          if (!live) return
          // Its end, whatever panel is open: the files stay with the draft, if that stays, not here.
          const over = delivery.step === 'recorded' || delivery.step === 'failed'
          if (over) cancels.current.delete(task)
          setSent(all => ({ ...all, [task]: { ...r, files: over ? [] : r.files, delivery } }))
        }
        const recorded = ({ id, progress }: Recorded) => {
          if (live && progress === 'confirmed') drafts.delete(task)
          step({ step: 'recorded', id })
        }
        const send = async () => {
          step({ step: 'sending' })
          try {
            const got = await answerGate(task, r.result === 'problem' ? { result: 'problem', text: r.note } : { result: 'done', text: r.note || null }, r.files.map(f => f.file))
            recorded(recordedOf(notRead(got) ? got.written.answer : got.answer))
          } catch (error) {
            console.warn(error)
            if (refused(error)) return step({ step: 'failed', error })
            step({ step: 'unknown' })
            await check()
          }
        }
        // Before another one is offered, the gate itself says whether it has this one.
        const check = async () => {
          if (!live) return
          try {
            const { answers } = (await calls.taskWhole(task)).task
            const mine = answers?.find(a => !known.includes(a.id) && a.result === r.result && (a.text ?? '') === r.note)
            if (mine) recorded(mine)
            else step({ step: 'failed' })
          } catch (error) {
            console.warn(error)
            if (error instanceof SignedOut) return
            timer = setTimeout(() => void check(), CHECK_MS)
          }
        }
        step({ step: 'pending' })
        timer = setTimeout(() => void send(), HOLD_MS)
      },
      undo(task: string) {
        cancels.current.get(task)?.()
        cancels.current.delete(task)
        drop(task)
      },
      close(task: string) {
        cancels.current.get(task)?.()
        cancels.current.delete(task)
        drafts.delete(task)
        drop(task)
      },
    }
  }, [drafts])
  return useMemo(() => ({ drafts, sent, ...acts }), [drafts, sent, acts])
}
