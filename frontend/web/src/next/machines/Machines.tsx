// The machines (page.md 6.2), the whole middle's width: "+ machine" on top (W7), then one card per
// machine (R3), one open, the others folded; the open one is the address's (`/machines/<id>`),
// this machine's when the address names none. Opening another folds the one open.
// The user copies the command that joins a machine on its card or just after registration.
// The page keeps its cards while it is open (lib/kept.ts), and a card its height whatever is read
// of its machine: only the user's own act moves what is under it.
import { hasText } from '@/i18n/next'
import { reasonText } from '../api/text'
import type { MachineRefusal } from '../api/wire'
import { useSince } from '../agents/text'
import { useMinute } from '../lib/clock'
import { TONE } from '../app/roles'
import { visible } from '@/content/visible'
import { useEffect, useId, useRef, useState } from 'react'
import { ChevronDown, ChevronRight, Ellipsis, Monitor, Plus } from 'lucide-react'
import { contentLang } from '@/i18n'
import { CopyButton } from '@/ui/CopyButton'
import { Button } from '@/ui/primitives/button'
import { Tip } from '@/ui/Tip'
import { cn } from '@/lib/utils'
import { ActionItem, ActionMenu } from '@/ui/ActionMenu'
import * as calls from '../api/calls'
import { notRead } from '../api/client'
import type { UserMachine as Machine } from '../api/calls'
import { useLive } from '../api/useLive'
import { FailedRead, Placeholder } from '../app/frames'
import { Announced, useAnnounce } from '../app/Announced'
import { Redraw } from '../app/Placed'
import { go } from '../app/route'
import { changes, useKept } from '../lib/kept'
import { ActDialog, Field } from '../projects/forms'
import { Card, type Fact } from './Card'
import { useMachinesText } from './text'

export function Machines({ open }: { open?: string }) {
  const { t } = useMachinesText()
  const live = useLive('machines', ['projects', 'agents'], calls.machines)
  const [adding, setAdding] = useState(false)
  const kept = useKept(live.data?.items, m => m.id)
  const list = useRef<HTMLUListElement>(null)
  const [made, setMade] = useState<{ id: string; name: string } | null>(null)
  if (live.error !== undefined && live.data === undefined) return <FailedRead error={live.error} retry={live.retry} />
  if (live.data === undefined) return <Placeholder />
  const { this: here, socket, items } = live.data
  // The address's card is open; with none named, this machine's.
  const picked = open ?? here
  return (
    <Announced>
    <div className="min-h-0 flex-1 overflow-y-auto" data-machines="">
      <div className="flex flex-col gap-3 px-5 py-4">
        <div className="flex items-center gap-2">
          <Button size="xs" variant="outline" onClick={() => setAdding(true)} data-add-machine="">
            <Plus aria-hidden size={12} />
            {t('add')}
          </Button>
          <div className="ml-auto flex">
            <Redraw
              count={changes(kept)}
              onAct={() => {
                kept.again()
                list.current?.focus()
              }}
            />
          </div>
        </div>
        {/* An id that was removed joins no more. */}
        {made && items.find(m => m.id === made.id)?.state !== 'removed' && (
          <div role="status" className="flex flex-col gap-1 rounded-md border border-line bg-surface p-3 text-sm" data-made={made.id}>
            <p>{t('made', { name: visible(made.name) })}</p>
            <p className="text-xs text-ink-2">{t('madeHint')}</p>
            <code className="break-all font-mono text-xs">{visible(joinCommand(made.id, socket))}</code>
            <Join id={made.id} socket={socket} />
          </div>
        )}
        <ul ref={list} tabIndex={-1} aria-label={t('list')} className="flex flex-col gap-2 outline-none">
          {kept.shown.map(({ row: m }) => (
            <MachineCard socket={socket} key={m.id} machine={m} here={m.id === here} open={m.id === picked} />
          ))}
        </ul>
      </div>
      {adding && (
        <AddMachine
          onClose={() => setAdding(false)}
          onMade={m => {
            setMade(m)
            kept.own(m.id, 'comes')
          }}
        />
      )}
    </div>
    </Announced>
  )
}

const reached = (id: string, socket: string) => JSON.stringify({ machine_id: id, socket })

/** What the user runs on another machine to join it, with their own ssh name in place of `always-on` (machines.md 4). */
export const joinCommand = (id: string, socket: string) =>
  `workriver init --data ~/workriver-data --ssh always-on --join '${reached(id, socket).replaceAll("'", '\\u0027')}'`

function Join({ id, socket, here = false }: { id: string; socket: string; here?: boolean }) {
  const { t } = useMachinesText()
  return <CopyButton className="w-fit max-w-full whitespace-normal" text={here ? reached(id, socket) : joinCommand(id, socket)} label={t(here ? 'copyId' : 'copyJoin')} />
}

/** What a machine's card says of its connection, whole, in the order read: its refusals, the newest first, then the connection. */
function useSaid(m: Machine): Fact[] {
  const { t, lang } = useMachinesText()
  const since = useSince()
  const at = m.heard_at_ms
  const cut = m.state === 'active' && !m.connected && m.ever_connected
  useMinute(cut && at !== null)
  if (m.state === 'removed') return [{ id: 'removed', text: t('wasRemoved'), tone: 'text-ink-2' }]
  const time = (ms: number) => new Date(ms).toLocaleString(lang)
  const status = m.connected
    ? t('connected')
    : !m.ever_connected
      ? [t('never'), at !== null && t('added', { time: time(at) })].filter(Boolean).join(' · ')
      : at === null
        ? t('down')
        : `${t('cut', { time: time(at) })} · ${t('duration', { duration: since(at) })}`
  const refusal = (key: 'connectionRefused' | 'commandRefused', { at_ms, reason }: MachineRefusal) => {
    const known = hasText('api', `codes.${reason.code.replace(/\./g, '_')}`)
    const why = known ? reasonText(reason) : `${reason.message} (${reason.code})`
    return { id: `${key}:${at_ms}`, at_ms, text: t(key, { time: time(at_ms), reason: visible(why) }), tone: TONE.hold }
  }
  return [
    ...[m.connection_refused && refusal('connectionRefused', m.connection_refused), m.command_refused && refusal('commandRefused', m.command_refused)].filter(r => !!r).sort((a, b) => b.at_ms - a.at_ms),
    { id: 'connection', text: m.version ? `${t('service', { version: visible(m.version) })} · ${status}` : status, tone: cut ? TONE.hold : 'text-ink-2' },
  ]
}

/** One machine's card. Its head has one height: its name, and one line of what is said of it, cut, with how much more there is. */
function MachineCard({ machine: m, here, open, socket }: { socket: string; machine: Machine; here: boolean; open: boolean }) {
  const { t } = useMachinesText()
  const [removing, setRemoving] = useState(false)
  const said = useSaid(m)
  const [first, ...more] = said
  const id = useId()
  const announce = useAnnounce()
  const known = useRef(new Set(said.map(f => f.id)))
  const ids = said.map(f => f.id).join(' ')
  useEffect(() => {
    // A refusal that appears is said; a connection's words are in the footer's.
    for (const f of said) if ('at_ms' in f && !known.current.has(f.id)) announce(`${visible(m.name)}: ${f.text}`)
    known.current = new Set(said.map(f => f.id))
  }, [ids])
  return (
    <li className="rounded-md border border-line bg-surface" data-machine-card={m.id} data-open={open ? '' : undefined}>
      <div className="px-3 py-2" data-machine-head="">
        <div className="flex h-6 items-center gap-2">
          <Tip text={<span className="whitespace-pre-line">{said.map(f => f.text).join('\n')}</span>}>
            <button type="button" className="flex min-w-0 flex-1 items-center gap-1.5 text-left" aria-expanded={open} aria-describedby={id} onClick={() => go({ kind: 'machines', machine: m.id })}>
              {open ? <ChevronDown aria-hidden size={14} /> : <ChevronRight aria-hidden size={14} />}
              <Monitor aria-hidden size={14} strokeWidth={1.5} className="flex-none text-ink-2" />
              <b className="min-w-0 truncate text-sm font-[650]" lang={contentLang(m.name)}>
                {visible(m.name)}
              </b>
              {here && <span className="flex-none text-xs text-ink-2">{t('here')}</span>}
              {m.state === 'removed' && <span className="flex-none text-xs text-ink-2">{t('removed')}</span>}
            </button>
          </Tip>
          {/* Its place stays when the machine is removed, and its menu too while it is open. */}
          <div className="w-6 flex-none">
            <ActionMenu
              align="end"
              className="w-64"
              trigger={
                <button type="button" aria-label={t('menu', { name: visible(m.name) })} className="flex h-6 w-6 items-center justify-center rounded-[5px] text-ink-2 hover:bg-sunken hover:text-ink">
                  <Ellipsis aria-hidden size={14} />
                </button>
              }
              items={
                m.state === 'removed' ? null : (
                  <>
                    <Join id={m.id} socket={socket} here={here} />
                    {!here && <ActionItem onAct={() => setRemoving(true)}>{t('remove')}</ActionItem>}
                  </>
                )
              }
            />
          </div>
        </div>
        <div className="mt-0.5 flex h-4 items-baseline gap-2 text-xs">
          <p className={cn('min-w-0 flex-1 truncate', first!.tone)}>{first!.text}</p>
          {more.length > 0 && <span className="flex-none text-ink-2" data-more="">{t('more', { count: more.length })}</span>}
        </div>
        <p id={id} hidden>{said.map(f => f.text).join('. ')}</p>
      </div>
      {open && <Card machine={m} said={said} />}
      {removing && (
        <ActDialog open onOpenChange={o => !o && setRemoving(false)} title={t('removeTitle', { name: visible(m.name) })} ask={t('removeAsk', { name: visible(m.name) })} submit={t('remove')} danger onSubmit={() => calls.removeMachine(m.id)} />
      )}
    </li>
  )
}

/** W7: a machine registered under its name; the page makes its id and shows the command that joins it. */
function AddMachine({ onClose, onMade }: { onClose: () => void; onMade: (m: { id: string; name: string }) => void }) {
  const { t } = useMachinesText()
  const [name, setName] = useState('')
  const [id] = useState(() => crypto.randomUUID())
  return (
    <ActDialog
      open
      onOpenChange={o => !o && onClose()}
      title={t('addTitle')}
      submit={t('addSubmit')}
      disabled={!name.trim()}
      onSubmit={async () => {
        const r = await calls.addMachine({ id, name: name.trim() })
        onMade({ id: notRead(r) ? id : r.machine.id, name: name.trim() })
      }}
    >
      <p className="text-sm">{t('trust')}</p>
      <Field label={t('name')} value={name} onChange={setName} required />
    </ActDialog>
  )
}
