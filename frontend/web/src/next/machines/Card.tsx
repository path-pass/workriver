// A machine's card opened (page.md 6.2): its harnesses; its load (R20), read when the card opens
// and every 15 s while it is open and the page visible; its processes (R19),
// read on open, on connection changes and by "read again", never polled; its output files (R13). Load, processes
// and files are read from that machine; a removed one is read no more, and its card says which
// processes it was asked to end and never answered for. A refusal replaces the readings with its reason
// and "try again".
import { visible } from '@/content/visible'
import { Button } from '@/ui/primitives/button'
import { Fragment, useEffect, useRef, useState } from 'react'
import { contentLang } from '@/i18n'
import * as calls from '../api/calls'
import { Refused } from '../api/client'
import type { UserMachine as Machine } from '../api/calls'
import type { Harness, Load as LoadRead } from '../api/wire'
import { FailedRead, Placeholder } from '../app/frames'
import { TONE } from '../app/roles'
import { shortTime } from '../agents/line'
import { ActDialog } from '../projects/forms'
import { AddHarness } from './AddHarness'
import { Load } from './Load'
import { MachineProcesses, Unanswered } from './Processes'
import { useMachinesText } from './text'

/** How often an open card's load is read ([two-way], page.md 6.2). */
export const LOAD_EVERY_MS = 15_000

export function Card({ machine: m }: { machine: Machine }) {
  return (
    <div key={m.id} className="flex flex-col gap-4 border-t border-line px-3 py-3" data-card={m.id}>
      <Harnesses machine={m} />
      {m.state === 'removed' ? (
        <Unanswered sweeps={m.unanswered ?? []} />
      ) : (
        <Fragment key={String(m.connected)}>
          <LoadPart machine={m.id} />
          <MachineProcesses machine={m.id} />
        </Fragment>
      )}
    </div>
  )
}

/** The harnesses, a table that scrolls sideways when narrow: executable and version, the behaviour test, quota as last seen, an expired sign-in. */
function Harnesses({ machine: m }: { machine: Machine }) {
  const { t, lang } = useMachinesText()
  const signIns = m.sign_in
  const signIn = (h: string) => signIns.find(r => r.harness === h)
  const known = new Set(m.harnesses.map(h => h.harness))
  // A sign-in row of a harness the machine's rows do not name is still said.
  const others = signIns.filter(r => !known.has(r.harness))
  return (
    <section aria-label={t('harnesses')} className="flex flex-col gap-1">
      <div className="flex items-center gap-2">
        <h3 className="text-xs text-ink-2">{t('harnesses')}</h3>
        {m.state === 'active' && <AddHarness machine={m} />}
      </div>
      {m.harnesses.length === 0 ? (
        <p className="text-xs text-ink-2">{t('noHarness')}</p>
      ) : (
        <div className="overflow-x-auto">
          <table className="w-full min-w-[560px] text-left text-xs" data-harnesses="">
            <thead className="text-ink-2">
              <tr>
                <th className="py-1 pr-3 font-normal">{t('col.harness')}</th>
                <th className="py-1 pr-3 font-normal">{t('col.version')}</th>
                <th className="py-1 pr-3 font-normal">{t('col.test')}</th>
                <th className="py-1 pr-3 font-normal">{t('col.quota')}</th>
                <th className="py-1 font-normal">{t('col.signIn')}</th>
                {m.state === 'active' && <th aria-label={t('removeHarness')} />}
              </tr>
            </thead>
            <tbody>
              {m.harnesses.map(h => {
                const s = signIn(h.harness)
                return (
                  <tr key={h.harness} className="border-t border-line align-baseline" data-harness={h.harness}>
                    <td className="py-1 pr-3 font-mono">{visible(h.harness)}</td>
                    <td className="py-1 pr-3">
                      <span className="font-mono" title={h.path === null ? undefined : visible(h.path)}>
                        {h.version === null ? t('noVersion') : visible(h.version)}
                      </span>
                    </td>
                    <td className="py-1 pr-3" data-test="">
                      {test(h, t)}
                    </td>
                    <td className="py-1 pr-3" data-quota="">
                      {h.quota_seen_at_ms !== null ? t('quotaSeen', { when: shortTime(h.quota_seen_at_ms, lang) }) : <span className="text-ink-2">—</span>}
                    </td>
                    <td className="py-1" data-sign-in="">
                      {s ? <span className={TONE.hold}>{t('signedOut', { since: shortTime(s.since_ms, lang), count: s.agents })}</span> : <span className="text-ink-2">—</span>}
                    </td>
                    {m.state === 'active' && (
                      <td className="pl-3 text-right">
                        <RemoveHarness machine={m} harness={h.harness} />
                      </td>
                    )}
                  </tr>
                )
              })}
            </tbody>
          </table>
        </div>
      )}
      {others.map(s => (
        <p key={s.harness} className={`text-xs ${TONE.hold}`} data-sign-in={s.harness}>
          {visible(s.harness)}: {t('signedOut', { since: shortTime(s.since_ms, lang), count: s.agents })}
        </p>
      ))}
    </section>
  )
}

/** The confirmation belongs to this row and goes away with it on refresh. */
function RemoveHarness({ machine, harness }: { machine: Machine; harness: string }) {
  const { t } = useMachinesText()
  const [open, setOpen] = useState(false)
  return (
    <>
      <Button type="button" variant="outline" size="xs" onClick={() => setOpen(true)}>
        {t('removeHarness')}
      </Button>
      {open && (
        <ActDialog
          open
          onOpenChange={setOpen}
          title={t('removeHarnessTitle', { machine: machine.name, harness })}
          ask={t('removeHarnessAsk')}
          submit={t('removeHarness')}
          danger
          onSubmit={() => calls.removeHarness(machine.id, harness)}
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
      <span className={TONE.hold} lang={contentLang(h.check_summary)}>
        {t('testFailed', { why: visible(h.check_summary) })}
      </span>
    )
  if (h.passed_version !== null) return t('testPassed', { version: visible(h.passed_version) })
  return <span className="text-ink-2">{t('notTested')}</span>
}

/**
 * The load part: read now, then every 15 s while drawn and the page visible; nothing runs while
 * hidden. Every trigger (the open, the timer, the page shown again, "try again") goes through one
 * entry: one request in flight, one timer. A cut or a failed read can clear on the next tick.
 */
export function LoadPart({ machine }: { machine: string }) {
  const { t } = useMachinesText()
  const [got, setGot] = useState<{ load?: LoadRead; error?: unknown }>({})
  const again = useRef(() => {})
  useEffect(() => {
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
  }, [machine])
  return (
    <section aria-label={t('load')} className="flex flex-col gap-1" data-load="">
      <h3 className="text-xs text-ink-2">{t('loadEvery', { seconds: LOAD_EVERY_MS / 1000 })}</h3>
      {got.load && <Load load={got.load} />}
      {got.error !== undefined ? <FailedRead error={got.error} retry={() => again.current()} /> : !got.load && <Placeholder rows={1} />}
    </section>
  )
}
