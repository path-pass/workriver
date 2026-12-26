// A gate's answer on its way: held three seconds, so that it can be taken back, then sent. Of the
// present page's app/App.tsx (what it holds) and api/actions.ts (the wait, the message). Kept for
// the page, by task: closing the panel in those seconds does not stop it.
import { createContext, useEffect, useMemo, useRef, useState } from 'react'
import { notRead } from '../../api/client'
import { answerGate } from '../../api/conversation'
import type { GateResult } from '../../api/wire'
import type { Local } from '../../attachments/bytes'
import type { GateDraft, GateDrafts } from './drafts'

/** How long an answer can be taken back, in ms. */
export const HOLD_MS = 3000

/**
 * pending   held here, and can be taken back
 * sending   gone from here, not answered yet
 * recorded  the service has it, accepted or not: `id` is its answer's, once that was read
 * failed    the service did not take it: the form is back as it was sent
 */
export type Delivery = { step: 'pending' | 'sending' } | { step: 'recorded'; id?: string } | { step: 'failed'; error: unknown }

/** An answer given in this page. */
export interface Sent {
  result: GateResult
  note: string
  files: Local[]
  at: string
}

export function deliver(record: () => Promise<{ id?: string }>, onStep: (d: Delivery) => void): () => void {
  onStep({ step: 'pending' })
  const out = setTimeout(() => {
    onStep({ step: 'sending' })
    record().then(({ id }) => onStep({ step: 'recorded', id }), error => { console.warn(error); onStep({ step: 'failed', error }) })
  }, HOLD_MS)
  return () => clearTimeout(out)
}

/** What a gate's answer says to the teamlead: the service's own words (work/mod.rs `answer_gate`). */
export const gateMessage = (r: { result: GateResult; note?: string }): string => `The user answered the gate: ${r.result}.${r.note ? `\n\n${r.note}` : ''}`

export interface Answers {
  drafts: GateDrafts
  sent: Record<string, Sent & { delivery: Delivery }>
  submit(task: string, draft: GateDraft): void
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
      submit(task: string, draft: GateDraft) {
        if (cancels.current.has(task)) return
        // What was written stays until the service has accepted it: taken back, not taken or
        // refused, the form is there again with all of it.
        const r: Sent = { result: draft.result, note: (draft.note ?? '').trim(), files: draft.files, at: new Date().toISOString() }
        const record = async () => {
          const got = await answerGate(task, r.result === 'problem' ? { result: 'problem', text: r.note } : { result: 'done', text: r.note || null }, r.files.map(f => f.file))
          if (notRead(got)) return {}
          if (got.answer.progress === 'confirmed') drafts.delete(task)
          return { id: got.answer.id }
        }
        cancels.current.set(task, deliver(record, delivery => {
          if (delivery.step === 'recorded' || delivery.step === 'failed') cancels.current.delete(task)
          setSent(all => ({ ...all, [task]: { ...r, delivery } }))
        }))
      },
      undo(task: string) {
        cancels.current.get(task)?.()
        cancels.current.delete(task)
        drop(task)
      },
      close(task: string) {
        drafts.delete(task)
        drop(task)
      },
    }
  }, [drafts])
  return useMemo(() => ({ drafts, sent, ...acts }), [drafts, sent, acts])
}
