// The machines (page.md 6.2), the whole middle's width: "+ machine" on top (W7), then one card per
// machine (R3), one open, the others folded; the open one is the address's (`/machines/<id>`),
// this machine's when the address names none. Opening another folds the one open.
// The user copies the command that joins a machine on its card or just after registration.
// The page keeps its cards while it is open (lib/kept.ts), and a card its height whatever is read
// of its machine: only the user's own act moves what is under it.
import { hasText } from '@/i18n/next'
import { reasonText } from '../api/text'
import type { MachineRefusal, Package } from '../api/wire'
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
  const [made, setMade] = useState<{ id: string; name: string; ssh: string } | null>(null)
  if (live.error !== undefined && live.data === undefined) return <FailedRead error={live.error} retry={live.retry} />
  if (live.data === undefined) return <Placeholder />
  const { this: here, socket, items, package: pack } = live.data
  // The name just typed, until that machine says its own.
  const command = (id: string) => joinCommand(id, socket, pack, items.find(m => m.id === id)?.ssh ?? (made?.id === id ? made.ssh : undefined))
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
            <p className="text-xs text-ink-2">{t(pack ? 'installHint' : 'madeHint')}</p>
            <code className="break-all font-mono text-xs">{visible(command(made.id))}</code>
            <Join command={command(made.id)} />
          </div>
        )}
        <ul ref={list} tabIndex={-1} aria-label={t('list')} className="flex flex-col gap-2 outline-none">
          {kept.shown.map(({ row: m }) => (
            <MachineCard command={m.id === here ? reached(m.id, socket) : command(m.id)} pack={pack} key={m.id} machine={m} here={m.id === here} open={m.id === picked} />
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

/** What install.sh's `--ssh` and the service (link/ssh.rs) take: never an option of ssh or a word of a shell. */
export const sshName = (name: string) => /^[\w.][\w.-]*(@[\w.][\w.-]*)*$/.test(name)

/** Takes the package from the always-on machine, by the name it has there, and runs its installer (services.md 10). */
const install = (p: Package, ssh: string) =>
  `mkdir -p -m 700 ~/workriver && ssh ${ssh} 'tar cz -C ${p.dir} ${p.version}' | tar xz -C ~/workriver && ~/workriver/${p.version}/install.sh`

/** What the user pastes on another machine to join it (machines.md 4). `always-on` stands for a name not known here. */
export function joinCommand(id: string, socket: string, pack?: Package, ssh = '') {
  const name = sshName(ssh) ? ssh : 'always-on'
  const join = `--ssh ${name} --join '${reached(id, socket).replaceAll("'", '\\u0027')}'`
  return pack ? `${install(pack, name)} ${join}` : `workriver init --data ~/workriver-data ${join}`
}

const otherVersion = (m: Machine, pack?: Package) => m.state !== 'removed' && m.version !== null && pack !== undefined && m.version !== pack.version

/**
 * What brings a machine to the data service's version. None at that version, when it has not said
 * its ssh name, or when its data is in a folder install.sh does not take. One that says no folder
 * is of before: install.sh finds it.
 */
export function upgradeCommand(m: Machine, here: boolean, pack?: Package): string | undefined {
  if (!pack || !otherVersion(m, pack) || (m.data !== undefined && !/^\/[\w./-]*$/.test(m.data ?? ''))) return
  const data = m.data === undefined ? '' : ` --data ${m.data}`
  if (here) return `${pack.dir}/${pack.version}/install.sh${data}`
  return m.ssh !== undefined && sshName(m.ssh) ? install(pack, m.ssh) + data : undefined
}

function Join({ command, here = false }: { command: string; here?: boolean }) {
  const { t } = useMachinesText()
  return <CopyButton className="w-fit max-w-full whitespace-normal" text={command} label={t(here ? 'copyId' : 'copyJoin')} />
}

/** What a machine's card says of its connection, whole, in the order read: its refusals, the newest first, then the connection. */
function useSaid(m: Machine, pack?: Package): Fact[] {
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
  const service = m.version && t(otherVersion(m, pack) ? 'otherService' : 'service', { version: visible(m.version), data: pack?.version })
  return [
    ...[m.connection_refused && refusal('connectionRefused', m.connection_refused), m.command_refused && refusal('commandRefused', m.command_refused)].filter(r => !!r).sort((a, b) => b.at_ms - a.at_ms),
    { id: 'connection', text: service ? `${service} · ${status}` : status, tone: cut ? TONE.hold : 'text-ink-2' },
  ]
}

/** One machine's card. Its head has one height: its name, and one line of what is said of it, cut, with how much more there is. */
function MachineCard({ machine: m, here, open, command, pack }: { command: string; pack?: Package; machine: Machine; here: boolean; open: boolean }) {
  const { t } = useMachinesText()
  const [removing, setRemoving] = useState(false)
  const said = useSaid(m, pack)
  const upgrade = upgradeCommand(m, here, pack)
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
                    <Join command={command} here={here} />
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
          {/* On the line of text, where nothing else is pressed: it can come and go. */}
          {upgrade !== undefined && <CopyButton className="h-4 flex-none self-center px-1" text={upgrade} label={t('copyUpgrade')} aria={t('upgradeHint', { name: visible(m.name), version: pack?.version })} />}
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
function AddMachine({ onClose, onMade }: { onClose: () => void; onMade: (m: { id: string; name: string; ssh: string }) => void }) {
  const { t } = useMachinesText()
  const [name, setName] = useState('')
  const [typed, setTyped] = useState('')
  const [id] = useState(() => crypto.randomUUID())
  const ssh = typed.trim()
  return (
    <ActDialog
      open
      onOpenChange={o => !o && onClose()}
      title={t('addTitle')}
      submit={t('addSubmit')}
      disabled={!name.trim() || !sshName(ssh)}
      // A user typed as far as its @ is not wrong yet.
      invalid={ssh && !sshName(ssh.replace(/(?<=.)@$/, '')) ? t('sshWrong') : null}
      onSubmit={async () => {
        const r = await calls.addMachine({ id, name: name.trim() })
        onMade({ id: notRead(r) ? id : r.machine.id, name: name.trim(), ssh })
      }}
    >
      <p className="text-sm">{t('trust')}</p>
      <Field label={t('name')} value={name} onChange={setName} required />
      <Field label={t('ssh')} value={typed} onChange={setTyped} required placeholder="always-on" />
    </ActDialog>
  )
}
