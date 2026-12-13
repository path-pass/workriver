// The machines (page.md 6.2), the whole middle's width: "+ machine" on top (W7), then one card per
// machine (R3), one open, the others folded; the open one is the address's (`/machines/<id>`),
// this machine's when the address names none. Opening another folds the one open.
// A card: its name, "this machine" for the one that serves the page, its "⋯" with "copy id" and
// "remove" (W7, asked once; not on this machine's own card). Opened: its harnesses, its load,
// its processes and output files (Card.tsx). No version and no connection: neither is stored,
// and the connection is N5's (the manager's answer for P7).
import { visible } from '@/content/visible'
import { useState } from 'react'
import { ChevronDown, ChevronRight, Ellipsis, Monitor, Plus } from 'lucide-react'
import { contentLang } from '@/i18n'
import { CopyButton } from '@/ui/CopyButton'
import { Button } from '@/ui/primitives/button'
import { Popover, PopoverContent, PopoverTrigger } from '@/ui/primitives/popover'
import * as calls from '../api/calls'
import { notRead } from '../api/client'
import type { UserMachine as Machine } from '../api/calls'
import { useLive } from '../api/useLive'
import { FailedRead, Placeholder } from '../app/frames'
import { go } from '../app/route'
import { ActDialog, Field } from '../projects/forms'
import { Card } from './Card'
import { useMachinesText } from './text'

export function Machines({ open }: { open?: string }) {
  const { t } = useMachinesText()
  const live = useLive('machines', ['projects', 'agents'], calls.machines)
  const [adding, setAdding] = useState(false)
  const [made, setMade] = useState<{ id: string; name: string } | null>(null)
  if (live.error !== undefined && live.data === undefined) return <FailedRead error={live.error} retry={live.retry} />
  if (live.data === undefined) return <Placeholder />
  const { items, this: here } = live.data
  // The address's card is open; with none named, this machine's.
  const picked = open ?? here
  return (
    <div className="min-h-0 flex-1 overflow-y-auto" data-machines="">
      <div className="flex flex-col gap-3 px-5 py-4">
        <div className="flex items-center gap-2">
          <Button size="xs" variant="outline" onClick={() => setAdding(true)} data-add-machine="">
            <Plus aria-hidden size={12} />
            {t('add')}
          </Button>
        </div>
        {made && (
          <div role="status" className="flex flex-col gap-1 rounded-md border border-line bg-surface p-3 text-sm" data-made={made.id}>
            <p>{t('made', { name: visible(made.name) })}</p>
            <p className="flex items-center gap-2 font-mono text-xs">
              {made.id}
              <CopyButton text={made.id} label={t('copyId')} />
            </p>
            <p className="text-xs text-ink-2">{t('madeHint')}</p>
          </div>
        )}
        <ul className="flex flex-col gap-2">
          {items.map(m => (
            <MachineCard key={m.id} machine={m} here={m.id === here} open={m.id === picked} />
          ))}
        </ul>
      </div>
      {adding && <AddMachine onClose={() => setAdding(false)} onMade={setMade} />}
    </div>
  )
}

function MachineCard({ machine: m, here, open }: { machine: Machine; here: boolean; open: boolean }) {
  const { t } = useMachinesText()
  const [menu, setMenu] = useState(false)
  const [removing, setRemoving] = useState(false)
  return (
    <li className="rounded-md border border-line bg-surface" data-machine-card={m.id} data-open={open ? '' : undefined}>
      <div className="flex items-center gap-2 px-3 py-2">
        <button type="button" className="flex min-w-0 flex-1 items-center gap-1.5 text-left" aria-expanded={open} onClick={() => go({ kind: 'machines', machine: m.id })}>
          {open ? <ChevronDown aria-hidden size={14} /> : <ChevronRight aria-hidden size={14} />}
          <Monitor aria-hidden size={14} strokeWidth={1.5} className="flex-none text-ink-2" />
          <b className="min-w-0 truncate text-sm font-[650]" lang={contentLang(m.name)}>
            {visible(m.name)}
          </b>
          {here && <span className="flex-none text-xs text-ink-2">{t('here')}</span>}
          {m.state === 'removed' && <span className="flex-none text-xs text-ink-2">{t('removed')}</span>}
        </button>
        <Popover open={menu} onOpenChange={setMenu}>
          <PopoverTrigger asChild>
            <button type="button" aria-label={t('menu', { name: visible(m.name) })} className="flex h-6 w-6 flex-none items-center justify-center rounded-[5px] text-ink-2 hover:bg-sunken hover:text-ink">
              <Ellipsis aria-hidden size={14} />
            </button>
          </PopoverTrigger>
          <PopoverContent align="end" className="flex w-44 flex-col p-1">
            <CopyButton text={m.id} label={t('copyId')} />
            {!here && m.state === 'active' && (
              <button
                type="button"
                className="rounded-sm px-2 py-1.5 text-left text-sm hover:bg-sunken"
                onClick={() => {
                  setMenu(false)
                  setRemoving(true)
                }}
              >
                {t('remove')}
              </button>
            )}
          </PopoverContent>
        </Popover>
      </div>
      {open && <Card machine={m} />}
      {removing && (
        <ActDialog open onOpenChange={o => !o && setRemoving(false)} title={t('removeTitle', { name: visible(m.name) })} ask={t('removeAsk', { name: visible(m.name) })} submit={t('remove')} danger onSubmit={() => calls.removeMachine(m.id)} />
      )}
    </li>
  )
}

/** W7: a machine registered under its name; the page makes its id and shows it, to be written into that machine's configuration. */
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
      <Field label={t('name')} value={name} onChange={setName} required />
    </ActDialog>
  )
}
