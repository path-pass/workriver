// A machine's card opened (page.md 6.2), a region of one height that scrolls inside, so that
// nothing under it moves: what is said of the machine, whole; its load (R20), read when the card
// opens and every 15 s while it is open and the page visible; its harnesses; its processes (R19),
// read on open, on connection changes and by "read again", never polled; its output files (R13).
// Nothing above a control changes its height. Load, processes and files are read from that
// machine; a removed one is read no more, and its card says which processes it was asked to end
// and never answered for.
import { visible } from '@/content/visible'
import { Tip } from '@/ui/Tip'
import { cn } from '@/lib/utils'
import { useEffect, useRef, useState, type UIEvent } from 'react'
import { contentLang } from '@/i18n'
import * as calls from '../api/calls'
import { Refused } from '../api/client'
import type { UserMachine as Machine } from '../api/calls'
import type { Harness, Load as LoadRead } from '../api/wire'
import { FailedRead, Placeholder } from '../app/frames'
import { Placed, Redraw } from '../app/Placed'
import { useAppText } from '../app/text'
import { changes, useKept } from '../lib/kept'
import { TONE } from '../app/roles'
import { shortTime } from '../agents/line'
import { ActDialog } from '../projects/forms'
import { AddHarness } from './AddHarness'
import { Load } from './Load'
import { MachineProcesses, Unanswered } from './Processes'
import { useMachinesText } from './text'

/** How often an open card's load is read ([two-way], page.md 6.2). */
export const LOAD_EVERY_MS = 15_000

/** One thing said of a machine, whole. `at_ms`: a refusal's time. */
export interface Fact {
  id: string
  text: string
  /** The class of its colour. */
  tone: string
  at_ms?: number
}

export function Card({ machine: m, said }: { machine: Machine; said: Fact[] }) {
  const kept = useKept(m.harnesses, h => h.harness)
  // Opened on a machine there was: its load keeps its room should the machine be removed.
  const [had] = useState(m.state !== 'removed')
  const inside = useRef<HTMLDivElement>(null)
  // What is read under the reader's place gets shorter: the room down to that place stays until
  // they scroll up, or the browser would move the rows to fill it.
  const hold = (e: UIEvent<HTMLElement>) => {
    const { scrollTop, scrollHeight, clientHeight } = e.currentTarget
    inside.current!.style.minHeight = `calc(100% + ${Math.max(0, Math.min(Math.ceil(scrollTop), scrollHeight - clientHeight))}px)`
  }
  return (
    <div onScroll={hold} className="h-[min(420px,60vh)] overflow-y-auto border-t border-line [scrollbar-gutter:stable]" data-card={m.id}>
      <div ref={inside} className="flex flex-col gap-4 px-3 py-3">
        <Said machine={m} said={said} drawn={new Set(kept.shown.map(s => s.row.harness))} />
        {had && <LoadPart machine={m.id} connected={m.connected} over={m.state === 'removed'} />}
        <Harnesses machine={m} kept={kept} />
        {m.state === 'removed' ? <Unanswered sweeps={m.unanswered ?? []} /> : <MachineProcesses machine={m.id} name={m.name} connected={m.connected} />}
      </div>
    </div>
  )
}

/** What the head cuts, whole, and an expired sign-in of a harness that is not in the table: three lines that scroll by themselves. */
function Said({ machine: m, said, drawn }: { machine: Machine; said: Fact[]; drawn: ReadonlySet<string> }) {
  const { t, lang } = useMachinesText()
  return (
    <div role="group" tabIndex={0} aria-label={t('state')} className="h-12 overflow-y-auto text-xs leading-4 wrap-anywhere" data-said-whole="">
      {said.map(f => (
        <p key={f.id} className={f.tone}>{f.text}</p>
      ))}
      {m.sign_in.filter(s => !drawn.has(s.harness)).map(s => (
        <p key={s.harness} className={TONE.hold} data-sign-in={s.harness}>
          {visible(s.harness)}: {t('signedOut', { since: shortTime(s.since_ms, lang), count: s.agents })}
        </p>
      ))}
    </div>
  )
}

/** A cell's text on one line, cut; whole, with what `more` adds, on hover and focus. */
function Cut({ text, more, className, lang }: { text: string; more?: string; className?: string; lang?: string }) {
  return (
    <Tip text={more ? <span className="whitespace-pre-line">{`${text}\n${more}`}</span> : <span>{text}</span>}>
      <span tabIndex={0} className={cn('block truncate', className)} lang={lang} data-path={more}>{text}</span>
    </Tip>
  )
}

/**
 * The harnesses, a table that scrolls sideways when narrow: executable and version, the
 * behaviour test, quota as last seen, an expired sign-in. One line each, and the rows of the
 * card's opening until the user adds or removes one, or redraws the list.
 */
function Harnesses({ machine: m, kept }: { machine: Machine; kept: ReturnType<typeof useKept<Harness>> }) {
  const { t, lang } = useMachinesText()
  const part = useRef<HTMLElement>(null)
  const active = m.state === 'active'
  return (
    <section ref={part} tabIndex={-1} aria-label={t('harnesses')} className="flex flex-col gap-1 outline-none">
      <div className="flex h-6 items-center gap-2">
        <h3 className="text-xs text-ink-2">{t('harnesses')}</h3>
        {active && <AddHarness machine={m} onAdded={added => added.forEach(h => kept.own(h, 'comes'))} />}
        <div className="ml-auto flex">
          <Redraw
            count={changes(kept)}
            onAct={() => {
              kept.again()
              part.current?.focus()
            }}
          />
        </div>
      </div>
      {kept.shown.length === 0 ? (
        <p className="text-xs text-ink-2">{t('noHarness')}</p>
      ) : (
        <div className="overflow-x-auto">
          <table className="w-full min-w-[640px] table-fixed text-left text-xs" data-harnesses="">
            <thead className="text-ink-2">
              <tr>
                <th className="w-[14%] py-1 pr-3 font-normal">{t('col.harness')}</th>
                <th className="py-1 pr-3 font-normal">{t('col.version')}</th>
                <th className="py-1 pr-3 font-normal">{t('col.test')}</th>
                <th className="py-1 pr-3 font-normal">{t('col.quota')}</th>
                <th className="py-1 font-normal">{t('col.signIn')}</th>
                <th className="w-32" aria-label={active ? t('removeHarness') : undefined} />
              </tr>
            </thead>
            <tbody>
              {kept.shown.map(({ row: h, settled }) => {
                const s = m.sign_in.find(r => r.harness === h.harness)
                return (
                  <tr key={h.harness} className="h-8 border-t border-line" data-harness={h.harness}>
                    <td className="truncate pr-3 font-mono">{visible(h.harness)}</td>
                    <td className="pr-3">
                      <Cut className="font-mono" text={h.version === null ? t('noVersion') : visible(h.version)} more={h.path === null ? undefined : visible(h.path)} />
                    </td>
                    <td className="pr-3" data-test="">
                      {test(h, t)}
                    </td>
                    <td className="pr-3" data-quota="">
                      {h.quota_seen_at_ms !== null ? <Cut text={t('quotaSeen', { when: shortTime(h.quota_seen_at_ms, lang) })} /> : <span className="text-ink-2">—</span>}
                    </td>
                    <td data-sign-in="">
                      {s ? <Cut className={TONE.hold} text={t('signedOut', { since: shortTime(s.since_ms, lang), count: s.agents })} /> : <span className="text-ink-2">—</span>}
                    </td>
                    <td className="pl-3 text-right"><RemoveHarness machine={m} harness={h.harness} here={active && !settled} onRemoved={() => kept.own(h.harness, 'goes')} /></td>
                  </tr>
                )
              })}
            </tbody>
          </table>
        </div>
      )}
    </section>
  )
}

/** Its confirmation belongs to this row. `here`: the latest read has it, so it can be removed. */
function RemoveHarness({ machine, harness, here, onRemoved }: { machine: Machine; harness: string; here: boolean; onRemoved: () => void }) {
  const { t } = useMachinesText()
  const [open, setOpen] = useState(false)
  return (
    <>
      <Placed name="removeHarness" offered={here} target={null} onAct={() => setOpen(true)}>
        {t('removeHarness')}
      </Placed>
      {open && (
        <ActDialog
          open
          onOpenChange={setOpen}
          title={t('removeHarnessTitle', { machine: machine.name, harness })}
          ask={t('removeHarnessAsk')}
          submit={t('removeHarness')}
          danger
          invalid={here ? null : t(machine.state === 'removed' ? 'wasRemoved' : 'harnessGone')}
          onSubmit={() => calls.removeHarness(machine.id, harness).then(onRemoved)}
        />
      )}
    </>
  )
}

/**
 * The behaviour test's column: its failure (data.md: a failure, and only a failure, carries a
 * summary), the last version that passed, or "not tested". Running it (W34) is N3's.
 */
function test(h: Harness, t: ReturnType<typeof useMachinesText>['t']) {
  if (h.check_summary !== null)
    return (
      <Cut className={TONE.hold} lang={contentLang(h.check_summary)} text={t('testFailed', { why: visible(h.check_summary) })} />
    )
  if (h.passed_version !== null) return <Cut text={t('testPassed', { version: visible(h.passed_version) })} />
  return <span className="text-ink-2">{t('notTested')}</span>
}

/**
 * The load part: read now, then every 15 s while drawn and the page visible; nothing runs while
 * hidden. Every trigger (the open, the timer, the page shown again, "try again") goes through one
 * entry: one request in flight, one timer. A cut or a failed read can clear on the next tick.
 * `over`: its machine was removed; nothing is read or drawn, and its room stays.
 */
export function LoadPart({ machine, connected, over = false }: { machine: string; connected?: boolean; over?: boolean }) {
  const { t } = useMachinesText()
  const { t: app } = useAppText()
  const [got, setGot] = useState<{ load?: LoadRead; error?: unknown }>({})
  const again = useRef(() => {})
  useEffect(() => {
    if (over) return
    let alive = true
    let pending = false
    let refused = false
    let timer: ReturnType<typeof setTimeout> | undefined
    const later = () => {
      if (document.visibilityState !== 'hidden') timer = setTimeout(read, LOAD_EVERY_MS)
    }
    const read = () => {
      clearTimeout(timer)
      timer = undefined
      if (!alive || pending || refused || document.visibilityState === 'hidden') return
      pending = true
      calls.load(machine).then(
        load => {
          pending = false
          if (!alive) return
          setGot({ load })
          later()
        },
        error => {
          pending = false
          if (!alive) return
          if (error instanceof Refused) {
            setGot({ error })
            const code = error.refusal.code
            refused = !['machine.cut_off', 'machine.not_connected', 'machine.read_failed'].includes(code)
          } else setGot(g => ({ load: g.load, error }))
          if (!refused) later()
        },
      )
    }
    again.current = () => {
      refused = false
      read()
    }
    const shown = () => (document.visibilityState === 'hidden' ? clearTimeout(timer) : read())
    document.addEventListener('visibilitychange', shown)
    read()
    return () => {
      alive = false
      clearTimeout(timer)
      document.removeEventListener('visibilitychange', shown)
    }
  }, [machine, connected, over])
  return (
    <section aria-label={t('load')} className={cn('flex flex-col gap-1', over && 'invisible')} data-load="">
      <div className="flex h-6 items-center gap-2">
        <h3 className="min-w-0 truncate text-xs text-ink-2">{t('loadEvery', { seconds: LOAD_EVERY_MS / 1000 })}</h3>
        <Placed name="tryAgain" offered={got.error !== undefined} target={null} onAct={() => again.current()} className="ml-auto flex-none">
          {app('tryAgain')}
        </Placed>
      </div>
      {/* One room whatever it says: the hour, the numbers in two lines and why a reading failed; more scrolls. */}
      <div role="group" tabIndex={0} aria-label={t('load')} className="h-[92px] overflow-y-auto">
        {got.load && <Load load={got.load} />}
        {got.error !== undefined ? <FailedRead error={got.error} /> : !got.load && <Placeholder rows={1} />}
      </div>
    </section>
  )
}
