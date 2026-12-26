// A gate's card (page.md 8.2, W26): its name, title and text (a command in a code block has
// "copy", as every code block has); "done" and "problem" (with what happened) while it
// waits; every answer written for it, oldest first, each with its receipt (inputs.md 2.2: a
// gate answer has a receipt, not a delivery). A gate whose predecessor was dropped says so and
// is still answerable. The write names the gate the card shows; what it wrote comes back with
// the conversation's next read (the `work` and `inputs` notices).
import { visible } from '@/content/visible'
import { Button } from '@/ui/primitives/button'
import { useAct } from '../../api/act'
import { notRead } from '../../api/client'
import * as calls from '../../api/calls'
import type { GateAnswer, GateIn, TaskDetail } from '../../api/wire'
import { RefusalLine } from '../../app/frames'
import { TONE } from '../../app/roles'
import { Field } from '../../projects/forms'
import { MessageText } from '../Message'
import { useOpened } from '../opened'
import { useChatText } from '../text'
import type { Carded } from './Card'
import { useTaskName } from './Records'
import { useWritten } from './written'

type GateTask = TaskDetail & { answers?: GateAnswer[] }

export function Gate({ m, task: drawn }: { m: Carded; task: GateTask }) {
  const { t } = useChatText()
  const w = useWritten(drawn)
  const task = w.shown
  const name = useTaskName(task)
  const waiting = task.state === 'waiting'
  // "fail" opened and its text, kept by the message's id outside the row (opened.ts).
  const draft = useOpened<VerdictDraft>(m.id, 'verdict', NO_VERDICT)
  return (
    <>
      <div className="flex min-w-0 flex-wrap items-baseline gap-x-1.5 text-xs text-ink-2">
        <span className="font-mono text-ink">{name}</span>
        <span>
          {t('head.kinds.gate')}: <span className="text-ink">{visible(task.title)}</span>
        </span>
        <span className={waiting ? TONE.you : undefined} data-gate-state={task.state}>
          · {waiting ? t('head.states.waiting') : t('head.states.answered')}
        </span>
      </div>
      {task.predecessor_dropped && <p className="text-xs text-hold-ink">{t('card.gate.predecessorDropped')}</p>}
      <MessageText m={{ ...m, text: task.text, long: false }} />
      {task.answers && task.answers.length > 0 && (
        <ol className="flex flex-col gap-0.5" data-answers="">
          {task.answers.map(a => (
            <Answer key={a.id} a={a} />
          ))}
        </ol>
      )}
      {waiting && <Verdicts task={task.id} off={w.wrote} took={w.took} draft={draft} />}
    </>
  )
}

/** A gate's own receipt in section 9's words. */
function Answer({ a }: { a: GateAnswer }) {
  const { t } = useChatText()
  const verdict = t(`card.gate.${a.result}`)
  const answered = a.word === 'took_effect'
  return (
    <li className="text-xs" data-answer={a.progress}>
      <span className={answered ? 'text-water-ink' : 'text-ink'}>{answered ? t('ask.answered', { given: verdict }) : verdict}</span>
      {a.text !== null && <span className="whitespace-pre-wrap text-ink"> · {visible(a.text)}</span>}
      {!answered && (
        <span className="text-ink-2"> · {a.reason === null ? t(`word.${a.word}`) : t(`card.gate.receipt.${a.reason}`)}</span>
      )}
    </li>
  )
}

/** Whether "problem" is opened, and the text written for it. */
export interface VerdictDraft {
  failing: boolean
  why: string
}

export const NO_VERDICT: VerdictDraft = { failing: false, why: '' }

/**
 * "done", and "problem" with what happened (inputs.md 2.2: it needs its text). The card's and its
 * row's in "needs you", each keeping its `draft` where its rows are kept. Off while `off` (a
 * write came back, written.ts); `took` is told what came back.
 */
export function Verdicts({ task, off, took, draft }: { task: string; off: boolean; took: (after: GateTask | null) => void; draft: [VerdictDraft, (d: VerdictDraft) => void] }) {
  const { t } = useChatText()
  const act = useAct()
  const [{ failing, why }, set] = draft
  // A draft with nothing in it is the default itself, so a row keeps nothing for it (opened.ts).
  const setDraft = (d: VerdictDraft) => set(d.failing || d.why !== '' ? d : NO_VERDICT)
  const setFailing = (on: boolean) => setDraft({ failing: on, why })
  const setWhy = (text: string) => setDraft({ failing, why: text })
  const busy = act.busy || off
  const send = (v: GateIn) =>
    void act.run(() => calls.answerGate(task, v)).then(r => {
      if (r !== null) took(notRead(r.value) ? null : r.value.task)
    })
  return (
    <div className="flex flex-col gap-1.5" data-verdicts="">
      {failing ? (
        <>
          <Field label={t('card.gate.why')} value={why} onChange={setWhy} lines={3} />
          <div className="flex gap-1.5">
            <Button size="sm" variant="outline" disabled={busy || why.trim() === ''} onClick={() => send({ result: 'problem', text: why })}>
              {t('card.gate.sendProblem')}
            </Button>
            <Button size="sm" variant="ghost" disabled={busy} onClick={() => setFailing(false)}>
              {t('card.cancel')}
            </Button>
          </div>
        </>
      ) : (
        <div className="flex gap-1.5">
          <Button size="sm" disabled={busy} onClick={() => send({ result: 'done' })}>
            {t('card.gate.done')}
          </Button>
          <Button size="sm" variant="outline" disabled={busy} onClick={() => setFailing(true)}>
            {t('card.gate.problemOpen')}
          </Button>
        </div>
      )}
      {act.error !== null && <RefusalLine error={act.error} />}
    </div>
  )
}
