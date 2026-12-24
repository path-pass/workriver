// A machine's processes and output files (page.md 6.2, R19, R13, R24): read from that machine when
// the card opens, on connection changes and by "read again", never polled. Two groups: its agents' processes, by agent,
// and the leftovers (a marker that names an agent not there, a start its row has left, or a
// start stopped or closed). Select one or all, "end" asks once with the list (W30), then each
// says "ended", "still running" or "could not be checked: not signalled" by the sweep's receipt
// (P5's words). Each agent by its name, in the groups, the files and the dialog. The machine's
// sweeps not final, each process with its word. Under the list, always, the one sentence
// (decision 97). Its output files: each agent's, the service's total, a warning when the total
// is above 10 GiB (sidecar.md). A refusal: its own words and
// "try again", never an empty list.
import { useState } from 'react'
import { Button } from '@/ui/primitives/button'
import { visible } from '@/content/visible'
import * as calls from '../api/calls'
import type { Listed, MachineProcesses as Read, Sweep } from '../api/wire'
import { FailedRead, Placeholder } from '../app/frames'
import { TONE } from '../app/roles'
import { One, processKey as key, SweepFailed, sweepWord, useProcessList, useSweepWords } from '../agents/output/Processes'
import { useAgentsText } from '../agents/text'
import { ActDialog } from '../projects/forms'
import { bytes } from './Load'
import { useMachinesText } from './text'
import type chatEn from '@/i18n/next/chat/en'
import { useText } from '@/i18n/next'

/** Above this total the output files are warned of (page.md 6.2, sidecar.md). */
const FILES_WARN = 10 * 1024 ** 3

/** Its agents' processes by agent, in the order listed, and the leftovers. */
export function groups(items: Listed[], incomplete?: Read['incomplete_by_agent']): { agents: [string, Listed[]][]; leftovers: Listed[] } {
  const by = new Map<string, Listed[]>()
  const leftovers: Listed[] = []
  for (const p of items) {
    if (p.listed !== 'generation') leftovers.push(p)
    else by.set(p.agent, [...(by.get(p.agent) ?? []), p])
  }
  for (const agent of Object.keys(incomplete ?? {})) if (!by.has(agent)) by.set(agent, [])
  return { agents: [...by], leftovers }
}

export function MachineProcesses({ machine }: { machine: string }) {
  const { t, lang } = useMachinesText()
  const { t: say } = useAgentsText()
  // A sweep's own word is a receipt's (section 9), as the conversation says it.
  const { t: receipt } = useText<typeof chatEn>('chat')
  const { list, error, read } = useProcessList(machine, machine, calls.machineProcesses)
  const [picked, setPicked] = useState<Set<string>>(new Set())
  // The list the dialog was opened on: what is ended, whatever is read meanwhile.
  const [asking, setAsking] = useState<Listed[] | null>(null)
  const [sweep, setSweep] = useState<string | null>(null)
  const words = useSweepWords(sweep)
  if (error !== undefined)
    return (
      <section aria-label={t('processes')} className="flex flex-col gap-1" data-machine-processes="">
        <h3 className="text-xs text-ink-2">{t('processes')}</h3>
        <FailedRead error={error} retry={read} />
      </section>
    )
  if (list === undefined) return <Placeholder rows={2} />
  // An agent by its name; one a leftover names that is not there, by its id.
  const nameOf = (agent: string) => (agent in list.names ? visible(list.names[agent]) : agent.slice(0, 8))
  const { agents, leftovers } = groups(list.items, list.incomplete_by_agent)
  const warning = (lines?: string[]) =>
    lines?.length ? (
      <>
        <p className={TONE.amber}>{say('proc.incomplete')}</p>
        {lines.map((l, i) => (
          <p key={i} className="font-mono text-ink-2">
            {visible(l)}
          </p>
        ))}
      </>
    ) : null
  const asked = asking && groups(asking)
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
        <One p={p} said={words.said(p)} />
      </ul>
    </div>
  )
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
                <span className="text-ink-2" data-agent-name="">
                  {nameOf(agent)}
                </span>
                {ps.map(row)}
                {warning(list.incomplete_by_agent?.[agent])}
              </div>
            ))
          )}
        </div>
        <div className="flex flex-col gap-0.5" data-group="leftovers">
          <h4 className="text-ink-2">{t('leftovers')}</h4>
          {leftovers.length === 0 ? <p className="text-ink-2">{t('none')}</p> : leftovers.map(row)}
          {warning(list.incomplete)}
        </div>
        <SweepFailed words={words} />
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
        <p className="text-ink-2" data-sentence="">
          {t('sentence')}
        </p>
      </section>
      <section aria-label={t('files')} className="flex flex-col gap-1 text-xs" data-files="">
        <h3 className="text-ink-2">
          {t('filesTotal', { total: bytes(list.total, lang), count: list.files.length })}
          {list.total > FILES_WARN && <span className={`ml-2 ${TONE.hold}`} data-files-large="">{t('large')}</span>}
        </h3>
        <ul className="flex flex-col gap-0.5">
          {list.files.map(f => (
            <li key={f.agent} className="flex gap-2" data-file={f.agent}>
              <span className="text-ink-2">{nameOf(f.agent)}</span>
              <span>{bytes(f.size, lang)}</span>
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
          <div className="flex flex-col gap-1 text-xs" data-asking="">
            {asked!.agents.map(([agent, ps]) => (
              <Asked key={agent} name={nameOf(agent)} ps={ps} />
            ))}
            {asked!.leftovers.length > 0 && <Asked name={t('leftovers')} ps={asked!.leftovers} />}
          </div>
        </ActDialog>
      )}
    </>
  )
}

/** The sweeps a removed machine left without an answer: the processes, and that nobody can tell. */
export function Unanswered({ sweeps }: { sweeps: Sweep[] }) {
  const { t } = useMachinesText()
  if (sweeps.length === 0) return null
  return (
    <section aria-label={t('processes')} className="flex flex-col gap-0.5 text-xs" data-sweeps="">
      <h3 className="text-ink-2">{t('processes')}</h3>
      <p>{t('sweepsUnknown')}</p>
      <ul>{sweeps.flatMap(s => s.processes.map(p => <One key={`${s.id}:${key(p)}`} p={p} />))}</ul>
    </section>
  )
}

/** Processes the dialog asks about, under whose they are. */
function Asked({ name, ps }: { name: string; ps: Listed[] }) {
  return (
    <div>
      <span className="text-ink-2">{name}</span>
      <ul className="flex flex-col gap-0.5">
        {ps.map(p => (
          <One key={key(p)} p={p} />
        ))}
      </ul>
    </div>
  )
}
