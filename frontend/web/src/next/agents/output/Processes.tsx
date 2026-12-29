// An agent's processes (page.md 5.3, R19), at the top of its output: read from its machine when
// the view opens and by "read again", never polled. Each: pid, started, command, how found.
// One rule (decision 95): every process listed has an end, as the service decides (it ends one
// found by its maker's record as much as one by its marker); the button counts them, asks once
// with the list it was opened on, and is a sweep of that list (W30), whose receipt then says of
// each "ended", "still running" or "could not be checked: not signalled".
import { useCallback, useEffect, useRef, useState } from 'react'
import { cn } from '@/lib/utils'
import { Button } from '@/ui/primitives/button'
import * as calls from '../../api/calls'
import { Broken } from '../../api/client'
import type { Agent, Listed, Processes as Read, Sweep } from '../../api/wire'
import { useLive } from '../../api/useLive'
import { FailedRead, Placeholder } from '../../app/frames'
import { TONE } from '../../app/roles'
import { ActDialog } from '../../projects/forms'
import { useAgentsText } from '../text'
import { visible, visibleStrict } from '@/content/visible'

export function Processes({ agent }: { agent: Agent }) {
  return <AgentProcesses key={`${agent.id}:${agent.machine}`} agent={agent} />
}

// A start measured from boot can recur with the same pid after a restart.
export const processKey = (p: Listed) => `${p.machine}:${p.boot}:${p.pid}:${p.start}`

/** Whether every process of `taken` is, by its identity, among those the latest reading confirms. */
export const isConfirmed = (taken: Listed[], confirmed: Listed[]) => {
  const now = new Set(confirmed.map(processKey))
  return taken.every(p => now.has(processKey(p)))
}

/** The machine card and the agent's output read once on open and on request only.
 * Never offer a sweep if the answer names a different machine. Another `connected` reads again by
 * itself. `list` is the answer to the latest reading, `last` the last one there was, and
 * `opening` counts the readings the user asked for that were answered. */
export function useProcessList<T extends Read>(id: string, machine: string | null, request: (id: string) => Promise<T>, connected?: boolean) {
  const [got, setGot] = useState<{ list?: T; error?: unknown; last?: T; opening: number }>({ opening: 0 })
  const [attempt, setAttempt] = useState(0)
  const started = useRef(0)
  useEffect(() => {
    let alive = true
    const asked = started.current !== attempt
    started.current = attempt
    const failed = (error: unknown) => setGot(g => ({ error, last: g.last, opening: g.opening }))
    setGot(g => ({ last: g.last, opening: g.opening }))
    const read = () => {
      if (document.visibilityState === 'hidden') return
      document.removeEventListener('visibilitychange', read)
      request(id).then(
        list => {
          if (!alive) return
          if (list.items.some(p => p.machine !== machine)) failed(new Broken('items[].machine'))
          else setGot(g => ({ list, last: list, opening: asked ? g.opening + 1 : g.opening }))
        },
        error => { if (alive) failed(error) },
      )
    }
    if (document.visibilityState === 'hidden') document.addEventListener('visibilitychange', read)
    else read()
    return () => {
      alive = false
      document.removeEventListener('visibilitychange', read)
    }
  }, [id, machine, request, attempt, connected])
  const read = () => setAttempt(n => n + 1)
  return { ...got, read }
}

function AgentProcesses({ agent }: { agent: Agent }) {
  const { t } = useAgentsText()
  // Which start a list is of: the one the page knew when it asked. Another start reads nothing by itself (page.md 5.3).
  const start = useRef(agent.generation)
  start.current = agent.generation
  const request = useCallback((id: string) => {
    const of = start.current
    return calls.agentProcesses(id).then(r => ({ ...r, of }))
  }, [])
  const { list, error, read } = useProcessList(agent.id, agent.machine, request)
  const previous = list !== undefined && list.of !== agent.generation
  // The list and machine the dialog was opened on: what is ended, if the latest reading still has all of it.
  const [asking, setAsking] = useState<{ machine: string; items: Listed[] } | null>(null)
  const [sweep, setSweep] = useState<string | null>(null)
  const dialog = asking && (
    <ActDialog
      open
      onOpenChange={o => !o && setAsking(null)}
      title={t('proc.endTitle', { name: agent.name })}
      ask={t('proc.endAsk', { count: asking.items.length })}
      submit={t('proc.endSubmit')}
      danger
      invalid={list === undefined ? t('proc.notConfirmed') : !previous && isConfirmed(asking.items, list.items) ? null : t('proc.changed')}
      onSubmit={() => calls.sweep(asking.machine, asking.items).then(r => setSweep(r.sweep.id))}
    >
      <ul className="flex flex-col gap-0.5 text-xs">
        {asking.items.map(p => (
          <One key={processKey(p)} p={p} previous={previous} />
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
        {/* The mark has its room in every list and is seen on one of the start before: nothing moves, and no width hides it. */}
        <div className="flex flex-wrap items-baseline gap-x-2">
          <p className="mr-auto flex min-w-0 flex-wrap gap-x-2 wrap-anywhere">
            <span className="text-ink-2">{t('proc.title', { count: list.items.length })}</span>
            <span className={cn('font-[600]', !previous && 'invisible')} data-previous="">{t('proc.previous')}</span>
          </p>
          <div className="flex flex-wrap items-baseline gap-x-2">
            <button type="button" className="text-ink-2 underline underline-offset-2" onClick={read} data-read-again="">
              {t('proc.readAgain')}
            </button>
            {list.items.length > 0 && machine && (
              <Button variant="outline" size="xs" disabled={previous} onClick={() => setAsking({ machine, items: list.items })} data-act="sweep">
                {t('proc.end', { count: list.items.length })}
              </Button>
            )}
          </div>
        </div>
        <Items key={sweep ?? ''} id={sweep} items={list.items} previous={previous} />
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
function Items({ id, items, previous }: { id: string | null; items: Listed[]; previous: boolean }) {
  const words = useSweepWords(id)
  return (
    <>
      <ul className="mt-1 flex flex-col gap-0.5">
        {items.map(p => (
          <One key={processKey(p)} p={p} said={words.said(p)} previous={previous} />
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

/** What `s` says of `p`: in progress until its report (which a removed machine cannot send any more), then ended, still running or could not be checked; null when it did not take `p`. */
export function sweepWord(s: Sweep, p: Listed, t: ReturnType<typeof useAgentsText>['t']): string | null {
  if (s.machine !== p.machine || !s.processes.some(x => processKey(x) === processKey(p))) return null
  const r = s.report
  if (r === null) return t(s.word === 'cannot_be_confirmed' ? 'proc.word.machine_removed' : 'proc.word.in_progress')
  const of = (l: { pid: number; start: string }[]) => l.some(x => x.pid === p.pid && x.start === String(p.start))
  return of(r.ended) ? t('proc.word.ended') : of(r.alive) ? t('proc.word.alive') : of(r.unverifiable) ? t('proc.word.unverifiable') : null
}

/** One process: pid, started, command, how it was listed, and what a sweep said of it. `previous`: of a list of the start before, where "its run" is not said, its room kept. */
export function One({ p, said, previous = false }: { p: Listed; said?: string | null; previous?: boolean }) {
  const { t, when } = useAgentsText()
  return (
    <li className="flex flex-wrap items-baseline gap-x-2" data-pid={p.pid}>
      <span className="font-mono">{p.pid}</span>
      <span className="text-ink-2">{when(p.start / 1000)}</span>
      <span className="min-w-0 font-mono break-all">{visibleStrict(p.command)}</span>
      <span className={cn('text-ink-2', previous && p.listed === 'generation' && 'invisible')} data-listed="">{t(`proc.listed.${p.listed}` as never)}</span>
      {said && <span data-said="">{said}</span>}
    </li>
  )
}
