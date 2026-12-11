// An agent's processes (page.md 5.3, R19), at the top of its output: read from its machine when
// the view opens and by "read again", never polled. Each: pid, started, command, how found.
// One rule (decision 95): every process listed has an end, as the service decides (it ends one
// found by its maker's record as much as one by its marker); the button counts them, asks once
// with the list it was opened on, and is a sweep of that list (W30), whose receipt then says of
// each "ended", "still running" or "could not be checked: not signalled".
import { useCallback, useEffect, useState } from 'react'
import { Button } from '@/ui/primitives/button'
import * as calls from '../../api/calls'
import type { Agent, Listed, Processes as Read, Sweep } from '../../api/types'
import { useLive } from '../../api/useLive'
import { FailedRead, Placeholder } from '../../app/frames'
import { TONE } from '../../app/roles'
import { ActDialog } from '../../projects/forms'
import { useAgentsText } from '../text'
import { visible, visibleStrict } from '@/content/visible'

export function Processes({ agent }: { agent: Agent }) {
  const { t } = useAgentsText()
  const [got, setGot] = useState<{ list?: Read; error?: unknown }>({})
  // The list and machine the dialog was opened on: what is ended, whatever is read meanwhile.
  const [asking, setAsking] = useState<{ machine: string; items: Listed[] } | null>(null)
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
  const dialog = asking && (
    <ActDialog
      open
      onOpenChange={o => !o && setAsking(null)}
      title={t('proc.endTitle', { name: agent.name })}
      ask={t('proc.endAsk', { count: asking.items.length })}
      submit={t('proc.endSubmit')}
      danger
      onSubmit={() => calls.sweep(asking.machine, asking.items).then(r => setSweep(r.sweep.id))}
    >
      <ul className="flex flex-col gap-0.5 text-xs">
        {asking.items.map(p => (
          <One key={`${p.pid}:${p.start}`} p={p} />
        ))}
      </ul>
    </ActDialog>
  )
  const machine = agent.machine
  const body =
    error !== undefined ? (
      <FailedRead error={error} retry={read} />
    ) : list === undefined ? (
      <Placeholder rows={1} />
    ) : list.items.length === 0 && list.complete && sweep === null ? null : (
      <div className="flex-none border-b border-line px-4 py-1.5 text-xs" data-processes="">
        <div className="flex items-baseline gap-2">
          <span className="text-ink-2">{t('proc.title', { count: list.items.length })}</span>
          <button type="button" className="text-ink-2 underline underline-offset-2" onClick={read} data-read-again="">
            {t('proc.readAgain')}
          </button>
          {list.items.length > 0 && machine && (
            <Button variant="outline" size="xs" className="ml-auto" onClick={() => setAsking({ machine, items: list.items })} data-act="sweep">
              {t('proc.end', { count: list.items.length })}
            </Button>
          )}
        </div>
        <Items key={sweep ?? ''} id={sweep} items={list.items} />
        {!list.complete && <p className={TONE.amber}>{t('proc.incomplete')}</p>}
        {list.incomplete?.map(l => (
          <p key={l} className="font-mono text-ink-2">
            {visible(l)}
          </p>
        ))}
      </div>
    )
  return (
    <>
      {body}
      {dialog}
    </>
  )
}

/** The list, each with its word once a sweep of it has its receipt. */
function Items({ id, items }: { id: string | null; items: Listed[] }) {
  const words = useSweepWords(id)
  return (
    <>
      <ul className="mt-1 flex flex-col gap-0.5">
        {items.map(p => (
          <One key={`${p.pid}:${p.start}`} p={p} said={words.said(p)} />
        ))}
      </ul>
      <SweepFailed words={words} />
    </>
  )
}

/** What a sweep says of the processes it took, and its receipt's failed read with a way to read it again. */
interface SweepWords {
  said: (p: Listed) => string | null
  /** The receipt could not be read, with nothing read before; undefined otherwise. */
  error: unknown
  retry: () => void
}

/**
 * What sweep `id` (W30) says of each process it took, by its receipt: read until its report
 * came, then kept. `said` is null for a process it did not take, or while there is no sweep.
 */
export function useSweepWords(id: string | null): SweepWords {
  const { t } = useAgentsText()
  // The last receipt whose report came: only `id`'s counts, so a later sweep is read in turn.
  const [kept, setKept] = useState<Sweep | null>(null)
  const ended = kept !== null && kept.id === id ? kept : null
  const receipt = useLive(id === null || ended ? null : `sweep:${id}`, ['inputs'], () => calls.sweepState(id!))
  useEffect(() => {
    if (receipt.data?.report) setKept(receipt.data)
  }, [receipt.data])
  const now: Sweep | undefined = ended ?? (receipt.data?.id === id ? receipt.data : undefined)
  return {
    said: (p: Listed) => (now ? sweepWord(now, p, t) : null),
    error: id !== null && !now ? receipt.error : undefined,
    retry: receipt.retry,
  }
}

/** A sweep's receipt that could not be read: its words and "try again", where its words go. */
export function SweepFailed({ words }: { words: SweepWords }) {
  if (words.error === undefined) return null
  return (
    <div data-sweep-failed="">
      <FailedRead error={words.error} retry={words.retry} />
    </div>
  )
}

/** What `s` says of `p`: in progress until its report, then ended, still running or could not be checked; null when it did not take `p`. */
export function sweepWord(s: Sweep, p: Listed, t: ReturnType<typeof useAgentsText>['t']): string | null {
  if (!s.processes.some(x => x.pid === p.pid && x.start === p.start)) return null
  const r = s.report
  if (r === null) return t('proc.word.in_progress')
  const of = (l: { pid: number }[]) => l.some(x => x.pid === p.pid)
  return of(r.ended) ? t('proc.word.ended') : of(r.alive) ? t('proc.word.alive') : of(r.unverifiable) ? t('proc.word.unverifiable') : null
}

/** One process: pid, started, command, how it was listed, and what a sweep said of it. */
export function One({ p, said }: { p: Listed; said?: string | null }) {
  const { t, when } = useAgentsText()
  return (
    <li className="flex flex-wrap items-baseline gap-x-2" data-pid={p.pid}>
      <span className="font-mono">{p.pid}</span>
      <span className="text-ink-2">{when(p.start / 1000)}</span>
      <span className="min-w-0 font-mono break-all">{visibleStrict(p.command)}</span>
      <span className="text-ink-2">{t(`proc.listed.${p.listed}` as never)}</span>
      {said && <span data-said="">{said}</span>}
    </li>
  )
}
