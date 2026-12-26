// A gate's result on its way: held three seconds, so that it can be taken back, then sent. Of the
// present page's app/App.tsx (what it holds) and api/actions.ts (the wait, the message).
import { useEffect, useRef, useState, type Dispatch, type SetStateAction } from 'react'
import { attachmentPath, detach, MANAGER, submitGate, type Delivery } from '@/api/actions'
import { MOCK } from '@/workspace/source'
import type { Attachment } from '@/attachments/types'
import { labelOf } from '@/content/choice/surface'
import { gateKey, type Act } from '@/work/actions'
import { waitsOn } from '@/work/select'
import type { GateResult, Task } from '@/work/types'
import { unitsOf } from '@/planning/select'
import type { Edits } from '@/workspace/edits'
import type { Workspace } from '@/workspace/types'
import { useTaskDrafts } from './drafts'
import { releaseGateFiles } from './GateForm'

export function deliver(to: string, message: string, record: () => Promise<void>, onStep: (d: Delivery) => void): () => void {
  onStep({ step: 'pending', to })
  if (!MOCK) {
    const out = setTimeout(() => record().then(() => onStep({ step: 'recorded', to }), e => { console.warn(e); onStep({ step: 'failed', to }) }), 3000)
    return () => clearTimeout(out)
  }
  const out = setTimeout(() => { console.info(`[workriver] to ${to}:\n${message}`); onStep({ step: 'delivered', to }) }, 3000)
  const taken = to === MANAGER ? 0 : setTimeout(() => onStep({ step: 'picked', to }), 5500)
  return () => { clearTimeout(out); clearTimeout(taken) }
}

const lines = (...l: (string | false | undefined)[]) => l.filter(Boolean).join('\n')
const files = (list: Attachment[]) => list.length > 0 && `  Attachments: ${list.map(attachmentPath).join(', ')}`

/** What a gate's result says to the agent waiting on it. */
export function gateMessage(gate: Task, r: GateResult): string {
  const picked = r.selected?.[0]
  return lines(
    r.result === 'answered' && picked !== undefined
      ? `Answered "${gate.title}": ${(gate.input.choice && labelOf(gate.input.choice, picked)) ?? picked}`
      : `${gate.gate === 'deploy' ? 'Manual deploy' : 'Manual test'} "${gate.title}": ${r.result === 'done' ? 'done' : 'problem found'}`,
    r.note && `Note: ${r.note}`,
    files(r.attachments),
    ...r.findings.flatMap(f => [
      `- ${f.severity}: ${f.problem}`,
      f.impact && `  If left: ${f.impact}`,
      f.evidence.length > 0 && `  Where: ${f.evidence.join(', ')}`,
      files(f.attachments),
    ]),
  )
}

export function useAnswers(data: Workspace | null, setEdits: Dispatch<SetStateAction<Edits>>) {
  // ---- what the user puts in, and where it is on its way ----
  const [delivery, setDelivery] = useState<Record<string, Delivery>>({})
  const [message, setMessage] = useState<Record<string, string>>({})
  const [retry, setRetry] = useState<Record<string, GateResult>>({})
  const taskDrafts = useTaskDrafts()
  const gateDrafts = taskDrafts.gates
  useEffect(() => {
    if (!data) return
    const closed = new Set([...gateDrafts.keys(), ...Object.keys(retry)])
    if (!closed.size) return
    // The optimistic overlay marks an outgoing result done before the service takes it.
    for (const unit of unitsOf(data)) for (const task of unit.tasks)
      if (task.kind === 'gate' && task.state === 'waiting') closed.delete(gateKey(unit, task))
    if (!closed.size) return
    for (const key of closed) {
      releaseGateFiles(gateDrafts.get(key), retry[key])
      gateDrafts.delete(key)
    }
    if ([...closed].some(key => retry[key]))
      setRetry(all => Object.fromEntries(Object.entries(all).filter(([key]) => !closed.has(key))))
  }, [data, gateDrafts, retry])
  const cancels = useRef<Record<string, () => void>>({})
  const track = (key: string) => (d: Delivery) => setDelivery(all => ({ ...all, [key]: d }))
  const sent = (key: string, out: { message: string; cancel: () => void }) => {
    cancels.current[key] = out.cancel
    setMessage(all => ({ ...all, [key]: out.message }))
  }
  const drop = <T,>(all: Record<string, T>, key: string) => { const { [key]: _gone, ...rest } = all; return rest }
  const act: Pick<Act, 'submitGate' | 'undo' | 'delivery' | 'message' | 'retry'> = {
    submitGate: (u, g, r) => {
      const key = gateKey(u, g)
      setEdits(e => ({ ...e, gates: { ...e.gates, [key]: r } }))
      setRetry(all => drop(all, key))
      // Not taken by the service: the gate is as it was, its form again with what was sent
      // (while the service still has it waiting), the line saying so.
      const step = track(key)
      sent(key, submitGate(u, g, r, waitsOn(u, g) ?? MANAGER, d => {
        step(d)
        if (d.step !== 'failed') return
        setEdits(e => ({ ...e, gates: drop(e.gates, key) }))
        setRetry(all => ({ ...all, [key]: r }))
      }))
    },
    undo: key => {
      cancels.current[key]?.()
      delete cancels.current[key]
      setEdits(e => {
        const g = e.gates[key]
        if (g) [...g.attachments, ...g.findings.flatMap(f => f.attachments)].forEach(detach)
        return { ...e, gates: drop(e.gates, key), decisions: drop(e.decisions, key) }
      })
      setDelivery(all => drop(all, key))
      setMessage(all => drop(all, key))
    },
    delivery,
    message,
    retry,
  }
  return act
}
