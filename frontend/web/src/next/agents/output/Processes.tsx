// An agent's processes (page.md 5.3, R19), at the top of its output: read from its machine when
// the view opens and by "read again", never polled. Each: pid, started, command, how found.
// One rule (decision 95): a process workriver can name (its marker) has an end; the button
// counts those, asks once with the list, and is a sweep of them (W30), whose receipt then says
// of each "ended", "still running" or "could not be checked: not signalled". One with no
// readable marker is told to be ended by hand.
import { useCallback, useEffect, useState } from 'react'
import { Button } from '@/ui/primitives/button'
import * as calls from '../../api/calls'
import type { Agent, Listed, Processes as Read, Sweep } from '../../api/types'
import { useLive } from '../../api/useLive'
import { FailedRead, Placeholder } from '../../app/frames'
import { TONE } from '../../app/roles'
import { ActDialog } from '../../projects/forms'
import { useAgentsText } from '../text'

export function Processes({ agent }: { agent: Agent }) {
  const { t } = useAgentsText()
  const [got, setGot] = useState<{ list?: Read; error?: unknown }>({})
  const [asking, setAsking] = useState(false)
  const [sweep, setSweep] = useState<string | null>(null)
  const read = useCallback(() => {
    setGot({})
    calls.agentProcesses(agent.id).then(
      list => setGot({ list }),
      error => setGot({ error }),
    )
  }, [agent.id])
  useEffect(read, [read])
  const { list, error } = got
  if (error !== undefined) return <FailedRead error={error} retry={read} />
  if (list === undefined) return <Placeholder rows={1} />
  const named = list.items.filter(p => p.found !== 'record')
  if (list.items.length === 0 && list.complete && sweep === null) return null
  return (
    <div className="flex-none border-b border-line px-4 py-1.5 text-xs" data-processes="">
      <div className="flex items-baseline gap-2">
        <span className="text-ink-2">{t('proc.title', { count: list.items.length })}</span>
        <button type="button" className="text-ink-2 underline underline-offset-2" onClick={read} data-read-again="">
          {t('proc.readAgain')}
        </button>
        {named.length > 0 && agent.machine && (
          <Button variant="outline" size="xs" className="ml-auto" onClick={() => setAsking(true)} data-act="sweep">
            {t('proc.end', { count: named.length })}
          </Button>
        )}
      </div>
      <Items id={sweep} items={list.items} />
      {!list.complete && <p className={TONE.amber}>{t('proc.incomplete')}</p>}
      {list.incomplete?.map(l => (
        <p key={l} className="font-mono text-ink-2">
          {l}
        </p>
      ))}
      {asking && agent.machine && (
        <ActDialog
          open
          onOpenChange={o => !o && setAsking(false)}
          title={t('proc.endTitle', { name: agent.name })}
          ask={t('proc.endAsk', { count: named.length })}
          submit={t('proc.endSubmit')}
          danger
          onSubmit={() => calls.sweep(agent.machine!, named).then(r => setSweep(r.sweep.id))}
        >
          <ul className="flex flex-col gap-0.5 text-xs">
            {named.map(p => (
              <One key={p.pid} p={p} />
            ))}
          </ul>
        </ActDialog>
      )}
    </div>
  )
}

/** The list, each with its word once a sweep of it has its receipt. */
function Items({ id, items }: { id: string | null; items: Listed[] }) {
  const { t } = useAgentsText()
  const receipt = useLive(id === null ? null : `sweep:${id}`, ['inputs'], () => calls.sweepState(id!))
  const said = (p: Listed) => {
    const s: Sweep | undefined = receipt.data
    if (!s || !s.processes.some(x => x.pid === p.pid && x.start === p.start)) return null
    const r = s.report
    if (r === null) return t('proc.word.in_progress')
    const of = (l: { pid: number }[]) => l.some(x => x.pid === p.pid)
    return of(r.ended) ? t('proc.word.ended') : of(r.alive) ? t('proc.word.alive') : of(r.unverifiable) ? t('proc.word.unverifiable') : null
  }
  return (
    <ul className="mt-1 flex flex-col gap-0.5">
      {items.map(p => (
        <One key={`${p.pid}:${p.start}`} p={p} said={said(p)} />
      ))}
    </ul>
  )
}

function One({ p, said }: { p: Listed; said?: string | null }) {
  const { t, when } = useAgentsText()
  return (
    <li className="flex flex-wrap items-baseline gap-x-2" data-pid={p.pid}>
      <span className="font-mono">{p.pid}</span>
      <span className="text-ink-2">{when(p.start / 1000)}</span>
      <span className="min-w-0 font-mono break-all">{p.command}</span>
      <span className="text-ink-2">{t(`proc.listed.${p.listed}` as never)}</span>
      {p.found === 'record' ? <span className={TONE.hold}>{t('proc.byHand', { pid: p.pid })}</span> : null}
      {said && <span data-said="">{said}</span>}
    </li>
  )
}
