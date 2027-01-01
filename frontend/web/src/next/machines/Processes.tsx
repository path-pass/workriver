// A machine's processes and output files (page.md 6.2, R19, R13, R24): read from that machine when
// the card opens, on connection changes and by "read again", never polled. Two groups: its agents' processes, by agent,
// and the leftovers (a marker that names an agent not there, a start its row has left, or a
// start stopped or closed). Select one or all, "end" asks once with the list (W30), then each
// says "ended", "still running" or "could not be checked: not signalled" by the sweep's receipt
// (P5's words). Each agent by its name, in the groups, the files and the dialog. The machine's
// sweeps not final, each process with its word. Under the list, always, the one sentence
// (decision 97). What the copies of the lines' code take, and its git. Its output files: each
// agent's, the service's total, a warning when the total is above 10 GiB (sidecar.md). A refusal:
// its own words, never an empty list.
// The rows are those the user opened or read: a reading that comes by itself, at a reconnection,
// confirms each by its identity or marks it gone, and what is new waits (lib/kept.ts). Until a
// reading has answered nothing can be picked or ended, by an open "end" neither.
import { useEffect, useId, useRef, useState } from 'react'
import { visible, visibleStrict } from '@/content/visible'
import { cn } from '@/lib/utils'
import { Tip } from '@/ui/Tip'
import * as calls from '../api/calls'
import { useApiText } from '../api/text'
import type { Listed, MachineProcesses as Processes, Sweep } from '../api/wire'
import { Placeholder, useRefusalWords } from '../app/frames'
import { Placed, Redraw } from '../app/Placed'
import { TONE } from '../app/roles'
import { useAppText } from '../app/text'
import { changes, useKept } from '../lib/kept'
import { isConfirmed, One, processKey as key, SweepFailed, sweepWord, useProcessList, useSweepWords } from '../agents/output/Processes'
import { useAgentsText } from '../agents/text'
import { ActDialog } from '../projects/forms'
import { bytes } from './Load'
import { useMachinesText } from './text'
import type chatEn from '@/i18n/next/chat/en'
import { useText } from '@/i18n/next'

/** Above this total the output files are warned of (page.md 6.2, sidecar.md). */
const FILES_WARN = 10 * 1024 ** 3

/** The group a process is listed in: its agent's, or the leftovers (null). */
const groupOf = (p: Listed) => (p.listed === 'generation' ? p.agent : null)

/** Its agents' processes by agent, in the order listed, then the agents `unread` names without one; and the leftovers. `as`: the reading of a process that says its group. */
export function groups(items: Listed[], unread: string[] = [], as = (p: Listed) => p): { agents: [string, Listed[]][]; leftovers: Listed[] } {
  const by = new Map<string, Listed[]>()
  const leftovers: Listed[] = []
  for (const p of items) {
    const agent = groupOf(as(p))
    if (agent === null) leftovers.push(p)
    else by.set(agent, [...(by.get(agent) ?? []), p])
  }
  for (const agent of unread) if (!by.has(agent)) by.set(agent, [])
  return { agents: [...by], leftovers }
}

export function MachineProcesses({ machine, name, connected }: { machine: string; name: string; connected?: boolean }) {
  const { t, lang } = useMachinesText()
  const { t: say, when } = useAgentsText()
  // A sweep's own word is a receipt's (section 9), as the conversation says it.
  const { t: receipt } = useText<typeof chatEn>('chat')
  const { t: app } = useAppText()
  const failure = useRefusalWords()
  const { list, error, last, opening, read } = useProcessList(machine, machine, calls.machineProcesses, connected)
  const kept = useKept(last?.items, key, opening)
  // What could not be read of an agent stands under it (the user), over the next agent's rows: kept as they are.
  const notes = useKept(last && Object.entries(last.incomplete_by_agent ?? {}), n => JSON.stringify(n), opening)
  const part = useRef<HTMLElement>(null)
  const rowId = useId()
  const [picked, setPicked] = useState<Set<string>>(new Set())
  // The list the dialog was opened on: what is ended, if the latest reading confirms all of it.
  const [asking, setAsking] = useState<Listed[] | null>(null)
  const [sweep, setSweep] = useState<string | null>(null)
  const words = useSweepWords(sweep)
  // A process gone from the machine is picked no more, should its row ever be confirmed again.
  useEffect(() => {
    if (last) setPicked(s => new Set(last.items.map(key).filter(k => s.has(k))))
  }, [last])
  // An agent by its name; one a leftover names that is not there, by its id.
  const nameOf = (agent: string) => (last && agent in last.names ? visible(last.names[agent]) : agent.slice(0, 8))
  // The groups as the list opened; what each row says as it is now.
  const { agents, leftovers } = groups(kept.shown.map(s => s.first), notes.shown.map(n => n.first[0]))
  const rows = new Map(kept.shown.map(s => [key(s.first), s]))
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
  // Under the same headings as in the list.
  const asked = asking && groups(asking, [], p => rows.get(key(p))?.first ?? p)
  // Only a row the latest reading confirms can be picked or ended; until it answers, none is.
  const confirmed = kept.shown.filter(s => !s.settled).map(s => s.row)
  const chosen = confirmed.filter(p => picked.has(key(p)))
  // What was taken when a press or the dialog began is checked against the latest reading as it acts.
  const holds = (taken: Listed[]) => list !== undefined && isConfirmed(taken, confirmed)
  // One that stays and is of another group now: its row waits for the redraw like one that goes.
  const moved = { came: [], left: kept.shown.filter(s => !s.settled && groupOf(s.row) !== groupOf(s.first)).map(s => key(s.row)), reordered: false }
  const ended = useRef(chosen.length)
  if (chosen.length > 0) ended.current = chosen.length
  const toggle = (p: Listed) =>
    setPicked(s => {
      const n = new Set(s)
      if (n.has(key(p))) n.delete(key(p))
      else n.add(key(p))
      return n
    })
  const row = (first: Listed) => {
    const { row: p, settled } = rows.get(key(first))!
    const id = `${rowId}-${key(p)}`
    const said = settled ? null : words.said(p)
    return (
      <div key={key(p)} className="flex h-5 items-center gap-2">
        <input type="checkbox" aria-label={t('pick', { pid: p.pid })} aria-describedby={id} checked={!settled && picked.has(key(p))} disabled={settled || list === undefined} onChange={() => toggle(p)} />
        <ul className="min-w-0 flex-1">
          <Tip text={visibleStrict(p.command)}>
            <li className={cn('flex min-w-0 items-baseline gap-x-2', settled && 'text-ink-2')} data-pid={p.pid}>
              <span className="flex-none font-mono">{p.pid}</span>
              <span className="flex-none text-ink-2">{when(p.start / 1000)}</span>
              <span id={id} className="min-w-0 truncate font-mono">{visibleStrict(p.command)}</span>
              <span className="flex-none text-ink-2">{say(`proc.listed.${p.listed}` as never)}</span>
              {settled && <span className="flex-none font-[600]" data-gone="">{t('gone')}</span>}
              {said && <span className="flex-none" data-said="">{said}</span>}
            </li>
          </Tip>
        </ul>
      </div>
    )
  }
  return (
    <>
      <section ref={part} tabIndex={-1} aria-label={t('processes')} className="flex flex-col gap-1.5 text-xs outline-none" data-machine-processes="">
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
          <h3 className="text-ink-2">{t('processes')}</h3>
          <Placed name="readAgain" link offered target={null} busy={list === undefined && error === undefined} onAct={read} className="text-ink-2">
            {say('proc.readAgain')}
          </Placed>
          <Placed name="pickAll" link offered={confirmed.length > 0} target={null} busy={list === undefined} onAct={() => setPicked(new Set(confirmed.map(key)))} className="text-ink-2">
            {t('pickAll')}
          </Placed>
          <div className="ml-auto flex items-center gap-2">
            <Redraw
              count={changes(kept, moved) ?? (changes(notes) === null ? null : 0)}
              onAct={() => {
                kept.again()
                notes.again()
                part.current?.focus()
              }}
            />
            <Placed name="sweep" offered={chosen.length > 0} target={chosen} busy={list === undefined} onAct={taken => holds(taken) && setAsking(taken)} className="w-32 flex-none">
              {t('endPicked', { count: ended.current })}
            </Placed>
          </div>
        </div>
        {/* Its own line, always there: why the last reading has no answer. */}
        <p role="alert" className="h-4 truncate text-ink" data-failed={error === undefined ? undefined : ''}>
          {error !== undefined && app('couldNotRead', { words: failure(error) })}
        </p>
        {last === undefined ? (
          error === undefined && <Placeholder rows={2} />
        ) : (
          <>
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
                    {/* One that no longer holds leaves its place empty. */}
                    {notes.shown.filter(n => n.first[0] === agent).map(n => (
                      <div key={agent} className={cn(n.settled && 'invisible')}>{warning(n.first[1])}</div>
                    ))}
                  </div>
                ))
              )}
            </div>
            <div className="flex flex-col gap-0.5" data-group="leftovers">
              <h4 className="text-ink-2">{t('leftovers')}</h4>
              {leftovers.length === 0 ? <p className="text-ink-2">{t('none')}</p> : leftovers.map(row)}
              {warning(last.incomplete)}
            </div>
            <SweepFailed words={words} />
            {(last.sweeps ?? []).length > 0 && (
              <div className="flex flex-col gap-0.5" data-sweeps="">
                <h4 className="text-ink-2">{t('sweeps')}</h4>
                {last.sweeps!.map(s => (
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
          </>
        )}
      </section>
      {last && <CodeHere name={name} copies={last.copies} git={last.git} />}
      {last && (
        <section aria-label={t('files')} className="flex flex-col gap-1 text-xs" data-files="">
          <h3 className="text-ink-2">
            {t('filesTotal', { total: bytes(last.total, lang), count: last.files.length })}
            {last.total > FILES_WARN && <span className={`ml-2 ${TONE.hold}`} data-files-large="">{t('large')}</span>}
          </h3>
          <ul className="flex flex-col gap-0.5">
            {last.files.map(f => (
              <li key={f.agent} className="flex gap-2" data-file={f.agent}>
                <span className="text-ink-2">{nameOf(f.agent)}</span>
                <span>{bytes(f.size, lang)}</span>
              </li>
            ))}
          </ul>
        </section>
      )}
      {asking && (
        <ActDialog
          open
          onOpenChange={o => !o && setAsking(null)}
          title={t('endTitle')}
          ask={say('proc.endAsk', { count: asking.length })}
          submit={say('proc.endSubmit')}
          danger
          invalid={holds(asking) ? null : say(list === undefined ? 'proc.notConfirmed' : 'proc.changed')}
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

/** What the machine has for the lines' code (machines.md 5.7, 8): what the copies take, where they are, and its git; nothing of what is not known. */
function CodeHere({ name, copies, git }: { name: string } & Pick<Processes, 'copies' | 'git'>) {
  const { t, lang } = useMachinesText()
  const { t: api } = useApiText()
  if (!copies && !git) return null
  return (
    <section className="flex flex-col gap-0.5 text-xs text-ink-2" data-code-here="">
      {copies && <p>{t(`copies.${copies.state}`, { total: copies.state === 'measured' ? bytes(copies.bytes, lang) : undefined })}</p>}
      {git?.state === 'found' && <p>{visible(t('git.found', { version: git.version }))}</p>}
      {git?.state === 'missing' && <p className={TONE.hold}>{t('git.missing')}</p>}
      {git?.state === 'too_old' && <p className={TONE.hold}>{visible(api('codes.diff_git_too_old', { machine: name, found: git.version, required: git.required }))}</p>}
    </section>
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
