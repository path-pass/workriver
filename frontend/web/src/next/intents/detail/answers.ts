// A gate's answer on its way: held three seconds, so that it can be taken back, then sent. Kept for
// the page, by task: closing the panel in those seconds does not stop it. Stopping it is not
// deleting what was written: that goes by the confirmed receipt of its own post or by "Discard".
import { createContext, useEffect, useMemo, useRef, useState } from 'react'
import * as calls from '../../api/calls'
import { Broken, notRead, Refused, SessionMoved, SignedOut, Unreachable } from '../../api/client'
import { answerGate } from '../../api/conversation'
import type { Reader } from '../../api/live'
import { useLiveContext } from '../../api/useLive'
import type { GateAnswer, GateIn, GateResult, TaskDetail } from '../../api/wire'
import type { Local } from '../../attachments/bytes'
import { written } from '../../chat/compose'
import type { GateDraft, GateDrafts } from './drafts'

/** What can be sent: a result is picked. */
type Picked = GateDraft & Required<Pick<GateDraft, 'result'>>

/** How long an answer can be taken back, in ms. */
export const HOLD_MS = 3000

/**
 * pending   held here, and can be taken back
 * sending   gone from here, not answered yet
 * unknown   gone, and no answer came back: it may be recorded, and the gate is read to see;
 *           `error`: that read was refused, and is made again when the user asks
 * over      so read, the gate no longer waits: `gate` is it as it was read. Whose answer it has is
 *           not known, so nothing is said of this one
 * recorded  the service has it, accepted or not: `id` is its answer's
 * failed    not recorded, the form is back as it was sent: the service refused it (`error`), or
 *           no answer came back and the gate, read after it, waits without it (no `error`)
 */
export type Delivery = { step: 'pending' | 'sending' } | { step: 'unknown'; error?: unknown } | { step: 'over'; gate: TaskDetail } | { step: 'recorded'; id: string } | { step: 'failed'; error?: unknown }

/** An answer given in this page; its files until it is recorded or refused. */
export interface Sent {
  /** The gate's intent. */
  intent: string
  /** The gate's title, and the words of what was picked, as the form had them. */
  title: string
  words: string
  result: GateResult
  /** The option picked, of an answer to a question. */
  picked?: string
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

/** A gate's answer in short, to copy while it is on its way: once it is recorded, the message the teamlead got is copied. `merge`: the commit a merge gate asks about. */
export const gateMessage = (r: { result: GateResult; picked?: string; note?: string }, merge?: string): string => merge ? `The user ${r.result === 'done' ? 'agreed' : 'did not agree'} to merge ${merge}.${r.note ? `\n\nThe user's note:\n${r.note}` : ''}` : `The user answered the gate: ${r.picked === undefined ? r.result : `option \`${r.picked}\``}.${r.note ? `\n\n${r.note}` : ''}`

export interface Answers {
  drafts: GateDrafts
  sent: Record<string, Sent & { delivery: Delivery }>
  /** `known`: the gate's answers as the form saw them, none of which is this one. */
  submit(task: string, intent: string, draft: Picked, known: readonly string[], says: Pick<Sent, 'title' | 'words'>): void
  /** Takes back an answer still in its seconds; one on its way is not. */
  undo(task: string): void
  /** Reads the gate again to see whether it has the answer (`unknown`). */
  recheck(task: string): void
  /** The gate no longer waits: nothing more is sent or said of an answer from here. What was written stays. */
  stop(task: string): void
  /** The user lets go of what was written, and of nothing else: what is known of the gate stays until its own read has it. */
  discard(task: string): void
}

export const AnswersContext = createContext<Answers | null>(null)

export function useAnswers(): Answers {
  const [sent, setSent] = useState<Answers['sent']>({})
  const [drafts] = useState<GateDrafts>(() => new Map())
  // The way back of each answer held or being sent: its presence keeps a second one out.
  const cancels = useRef(new Map<string, () => void>())
  // Those of them still in their seconds.
  const held = useRef(new Set<string>())
  // The gates read to see whether they have an answer that no reply came for.
  const checks = useRef(new Map<string, Reader>())
  const live = useLiveContext()
  useEffect(() => {
    const all = cancels.current
    return () => all.forEach(cancel => cancel())
  }, [])
  const acts = useMemo(() => {
    const stop = (task: string) => {
      held.current.delete(task)
      cancels.current.get(task)?.()
      cancels.current.delete(task)
      setSent(all => { const { [task]: _gone, ...rest } = all; return rest })
    }
    return {
      submit(task: string, intent: string, draft: Picked, known: readonly string[], says: Pick<Sent, 'title' | 'words'>) {
        if (cancels.current.has(task)) return
        // What was written stays until the service has accepted it: taken back, not taken or
        // refused, the form is there again with all of it.
        const r: Sent = { ...says, intent, result: draft.result, picked: draft.result === 'answered' ? draft.picked : undefined, note: written(draft.note), files: draft.files, at: new Date().toISOString() }
        let on = true
        let timer: ReturnType<typeof setTimeout>
        const unread = () => {
          const r = checks.current.get(task)
          if (r) live.closeView(r)
          checks.current.delete(task)
        }
        cancels.current.set(task, () => { on = false; clearTimeout(timer); unread() })
        const step = (delivery: Delivery) => {
          if (!on) return
          // Its end, whatever panel is open: the files stay with the draft, if that stays, not here.
          const over = delivery.step === 'recorded' || delivery.step === 'failed' || delivery.step === 'over'
          if (over) {
            cancels.current.delete(task)
            unread()
          }
          setSent(all => ({ ...all, [task]: { ...r, files: over ? [] : r.files, delivery } }))
        }
        const send = async () => {
          held.current.delete(task)
          step({ step: 'sending' })
          try {
            const said: GateIn = r.result === 'problem' ? { result: 'problem', text: r.note }
              : r.picked !== undefined ? { result: 'answered', option: r.picked, text: r.note || null }
                : { result: 'done', text: r.note || null }
            const got = await answerGate(task, said, r.files.map(f => f.file))
            const { id, progress } = recordedOf(notRead(got) ? got.written.answer : got.answer)
            if (on && progress === 'confirmed') drafts.delete(task)
            step({ step: 'recorded', id })
          } catch (error) {
            console.warn(error)
            if (refused(error)) return step({ step: 'failed', error })
            step({ step: 'unknown' })
            check()
          }
        }
        // Before another one is offered, the gate itself says whether it has this one: a view's
        // read as any other (api/live.ts), so not in a hidden tab, made again after no answer,
        // and not after a refusal but by a notice or the user.
        const check = () => {
          if (!on) return
          checks.current.set(task, live.open({
            kinds: ['work', 'inputs'],
            read: async () => {
              try {
                const gate = (await calls.taskWhole(task)).task
                if (gate.state !== 'waiting') return step({ step: 'over', gate })
                const mine = gate.answers?.find(a => !known.includes(a.id) && a.result === r.result && a.option === r.picked && (a.text ?? '') === r.note)
                step(mine ? { step: 'recorded', id: mine.id } : { step: 'failed' })
              } catch (error) {
                console.warn(error)
                if (error instanceof Unreachable) throw error
                step({ step: 'unknown', error })
              }
            },
          }))
        }
        held.current.add(task)
        step({ step: 'pending' })
        timer = setTimeout(() => void send(), HOLD_MS)
      },
      undo(task: string) {
        if (held.current.has(task)) stop(task)
      },
      recheck: (task: string) => checks.current.get(task)?.poke(),
      stop,
      discard(task: string) {
        drafts.delete(task)
        setSent(all => ({ ...all }))
      },
    }
  }, [drafts, live])
  return useMemo(() => ({ drafts, sent, ...acts }), [drafts, sent, acts])
}
