// A gate's card (page.md 8.2, W26): its name, title and text (a command in a code block has
// "copy", as every code block has); "pass" and "fail" (fail with what happened) while it
// waits; every answer written for it, oldest first, each with its receipt (inputs.md 2.2: a
// gate answer has a receipt, not a delivery). A gate whose predecessor was dropped says so and
// is still answerable. The write names the gate the card shows; what it wrote comes back with
// the conversation's next read (the `work` and `inputs` notices).
import { useState } from 'react'
import { visible } from '@/content/visible'
import { cn } from '@/lib/utils'
import { Button } from '@/ui/primitives/button'
import { useAct } from '../../api/act'
import * as calls from '../../api/calls'
import type { GateAnswer, TaskDetail } from '../../api/types'
import { RefusalLine } from '../../app/frames'
import { TONE } from '../../app/roles'
import { Field } from '../../projects/forms'
import { MessageText } from '../Message'
import { useChatText } from '../text'
import type { Carded } from './Card'
import { useTaskName } from './Records'

export function Gate({ m, task }: { m: Carded; task: TaskDetail & { answers?: GateAnswer[] } }) {
  const { t } = useChatText()
  const name = useTaskName(task)
  const waiting = task.state === 'waiting'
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
      {waiting && <Verdicts task={task.id} />}
    </>
  )
}

/** An answer written: its verdict and text, then its receipt in section 9's words. */
function Answer({ a }: { a: GateAnswer }) {
  const { t } = useChatText()
  return (
    <li className="text-xs" data-answer={a.progress}>
      <span className="text-ink">{t(`card.gate.${a.result}`)}</span>
      {a.text !== null && <span className="whitespace-pre-wrap text-ink"> · {visible(a.text)}</span>}
      <span className={cn('text-ink-2', a.progress === 'confirmed' && 'text-water-ink')}>
        {' · '}
        {a.reason === null ? t(`word.${a.word}`) : t(`card.gate.receipt.${a.reason}`)}
      </span>
    </li>
  )
}

/** "pass", and "fail" with what happened (inputs.md 2.2: fail needs its text). The card's and its row's in "needs you". */
export function Verdicts({ task }: { task: string }) {
  const { t } = useChatText()
  const act = useAct()
  const [failing, setFailing] = useState(false)
  const [why, setWhy] = useState('')
  const send = (v: calls.Verdict) => void act.run(() => calls.answerGate(task, v))
  return (
    <div className="flex flex-col gap-1.5" data-verdicts="">
      {failing ? (
        <>
          <Field label={t('card.gate.why')} value={why} onChange={setWhy} lines={3} />
          <div className="flex gap-1.5">
            <Button size="sm" variant="outline" disabled={act.busy || why.trim() === ''} onClick={() => send({ result: 'fail', text: why })}>
              {t('card.gate.sendFail')}
            </Button>
            <Button size="sm" variant="ghost" disabled={act.busy} onClick={() => setFailing(false)}>
              {t('card.cancel')}
            </Button>
          </div>
        </>
      ) : (
        <div className="flex gap-1.5">
          <Button size="sm" disabled={act.busy} onClick={() => send({ result: 'pass' })}>
            {t('card.gate.pass')}
          </Button>
          <Button size="sm" variant="outline" disabled={act.busy} onClick={() => setFailing(true)}>
            {t('card.gate.failOpen')}
          </Button>
        </div>
      )}
      {act.error !== null && <RefusalLine error={act.error} />}
    </div>
  )
}
