// A machine's processes and output files (page.md 6.2, R19, R13, R24): read from that machine when
// the card opens and by "read again", never polled. Two groups: its agents' processes, by agent,
// and the leftovers (a marker that names an agent not there, a start its row has left, or a
// start stopped or closed). Select one or all, "end" asks once with the list (W30), then each
// says "ended", "still running" or "could not be checked: not signalled" by the sweep's receipt
// (P5's words). The machine's sweeps not final, each process with its word. Under the list,
// always, the one sentence (decision 97). Its output files: each agent's, the total, a warning
// above 10 GiB. Read from another machine: the refusal's own words, never an empty list.
import { useCallback, useEffect, useState } from 'react'
import { Button } from '@/ui/primitives/button'
import { visible } from '@/content/visible'
import * as calls from '../api/calls'
import { Refused } from '../api/client'
import type { Listed, MachineProcesses as Read } from '../api/types'
import { FailedRead, Placeholder, RefusalLine } from '../app/frames'
import { TONE } from '../app/roles'
import { One, sweepWord, useSweepWords } from '../agents/output/Processes'
import { useAgentsText } from '../agents/text'
import { ActDialog } from '../projects/forms'
import { bytes } from './Load'
import { useMachinesText } from './text'
import type chatEn from '@/i18n/next/chat/en'
import { useText } from '@/i18n/next'

/** Above this an agent's output files are warned of (page.md 6.2). */
export const FILES_WARN = 10 * 1024 ** 3

const key = (p: Listed) => `${p.pid}:${p.start}`

/** Whether a refusal says the machine is read on itself (N4: another machine's reads are N5's). */
const elsewhere = (e: unknown) => e instanceof Refused && e.refusal.code === 'machine.elsewhere'

/** Its agents' processes by agent, in the order listed, and the leftovers. */
export function groups(items: Listed[]): { agents: [string, Listed[]][]; leftovers: Listed[] } {
  const by = new Map<string, Listed[]>()
  const leftovers: Listed[] = []
  for (const p of items) {
    if (p.listed !== 'generation') leftovers.push(p)
    else by.set(p.agent, [...(by.get(p.agent) ?? []), p])
  }
  return { agents: [...by], leftovers }
}

export function MachineProcesses({ machine }: { machine: string }) {
  const { t, lang } = useMachinesText()
  const { t: say } = useAgentsText()
  // A sweep's own word is a receipt's (section 9), as the conversation says it.
  const { t: receipt } = useText<typeof chatEn>('chat')
  const [got, setGot] = useState<{ list?: Read; error?: unknown }>({})
  const [picked, setPicked] = useState<Set<string>>(new Set())
  // The list the dialog was opened on: what is ended, whatever is read meanwhile.
  const [asking, setAsking] = useState<Listed[] | null>(null)
  const [sweep, setSweep] = useState<string | null>(null)
  const read = useCallback(() => {
    setGot({})
    calls.machineProcesses(machine).then(
      list => setGot({ list }),
      error => setGot({ error }),
    )
  }, [machine])
  useEffect(read, [read])
  const said = useSweepWords(sweep)
  const { list, error } = got
  if (error !== undefined)
    return (
      <section aria-label={t('processes')} className="flex flex-col gap-1" data-machine-processes="">
        <h3 className="text-xs text-ink-2">{t('processes')}</h3>
        {elsewhere(error) ? <RefusalLine error={error} /> : <FailedRead error={error} retry={read} />}
      </section>
    )
  if (list === undefined) return <Placeholder rows={2} />
  const { agents, leftovers } = groups(list.items)
  const chosen = list.items.filter(p => picked.has(key(p)))
  const toggle = (p: Listed) =>
    setPicked(s => {
      const n = new Set(s)
      if (n.has(key(p))) n.delete(key(p))
      else n.add(key(p))
      return n
    })
  const row = (p: Listed) => (
    <div key={key(p)} className="flex items-baseline gap-2">
      <input type="checkbox" aria-label={t('pick', { pid: p.pid })} checked={picked.has(key(p))} onChange={() => toggle(p)} />
      <ul className="min-w-0 flex-1">
        <One p={p} said={said(p)} />
      </ul>
    </div>
  )
  const total = list.files.reduce((n, f) => n + f.size, 0)
  return (
    <>
      <section aria-label={t('processes')} className="flex flex-col gap-1.5 text-xs" data-machine-processes="">
        <div className="flex items-baseline gap-2">
          <h3 className="text-ink-2">{t('processes')}</h3>
          <button type="button" className="text-ink-2 underline underline-offset-2" onClick={read} data-read-again="">
            {say('proc.readAgain')}
          </button>
          {list.items.length > 0 && (
            <button type="button" className="text-ink-2 underline underline-offset-2" onClick={() => setPicked(new Set(list.items.map(key)))} data-pick-all="">
              {t('pickAll')}
            </button>
          )}
          {chosen.length > 0 && (
            <Button variant="outline" size="xs" className="ml-auto" onClick={() => setAsking(chosen)} data-act="sweep">
              {t('endPicked', { count: chosen.length })}
            </Button>
          )}
        </div>
        <div className="flex flex-col gap-0.5" data-group="agents">
          <h4 className="text-ink-2">{t('agentsProcesses')}</h4>
          {agents.length === 0 ? (
            <p className="text-ink-2">{t('none')}</p>
          ) : (
            agents.map(([agent, ps]) => (
              <div key={agent} data-agent={agent}>
                {/* absent-part: the agent's name; a read of agents by a set of ids does not exist (the page shows its id) */}
                <span className="font-mono text-ink-2">{agent.slice(0, 8)}</span>
                {ps.map(row)}
              </div>
            ))
          )}
        </div>
        <div className="flex flex-col gap-0.5" data-group="leftovers">
          <h4 className="text-ink-2">{t('leftovers')}</h4>
          {leftovers.length === 0 ? <p className="text-ink-2">{t('none')}</p> : leftovers.map(row)}
        </div>
        {(list.sweeps ?? []).length > 0 && (
          <div className="flex flex-col gap-0.5" data-sweeps="">
            <h4 className="text-ink-2">{t('sweeps')}</h4>
            {list.sweeps!.map(s => (
              <div key={s.id} data-sweep={s.id}>
                <span className="text-ink-2" data-sweep-word={s.word}>
                  {receipt(`word.${s.word}`)}
                </span>
                <ul>
                  {s.processes.map(p => (
                    <One key={key(p)} p={p} said={sweepWord(s, p, say)} />
                  ))}
                </ul>
              </div>
            ))}
          </div>
        )}
        {!list.complete && <p className={TONE.amber}>{say('proc.incomplete')}</p>}
        {list.incomplete?.map(l => (
          <p key={l} className="font-mono text-ink-2">
            {visible(l)}
          </p>
        ))}
        <p className="text-ink-2" data-sentence="">
          {t('sentence')}
        </p>
      </section>
      <section aria-label={t('files')} className="flex flex-col gap-1 text-xs" data-files="">
        <h3 className="text-ink-2">{t('filesTotal', { total: bytes(total, lang), count: list.files.length })}</h3>
        <ul className="flex flex-col gap-0.5">
          {list.files.map(f => (
            <li key={f.agent} className="flex gap-2" data-file={f.agent}>
              <span className="font-mono text-ink-2">{f.agent.slice(0, 8)}</span>
              <span className={f.size > FILES_WARN ? TONE.hold : undefined}>{bytes(f.size, lang)}</span>
              {f.size > FILES_WARN && <span className={TONE.hold}>{t('large')}</span>}
            </li>
          ))}
        </ul>
      </section>
      {asking && (
        <ActDialog
          open
          onOpenChange={o => !o && setAsking(null)}
          title={t('endTitle')}
          ask={say('proc.endAsk', { count: asking.length })}
          submit={say('proc.endSubmit')}
          danger
          onSubmit={() =>
            calls.sweep(machine, asking).then(r => {
              setSweep(r.sweep.id)
              setPicked(new Set())
            })
          }
        >
          <ul className="flex flex-col gap-0.5 text-xs">
            {asking.map(p => (
              <One key={key(p)} p={p} />
            ))}
          </ul>
        </ActDialog>
      )}
    </>
  )
}
