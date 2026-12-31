// The actions of W1 to W17 (page.md 10) as dialogs, each one POST naming the exact target.
// What the page shows after one is read again by the notice the write makes (live.ts); a
// write that adds or makes a thing the user then looks at (a project, an intent, a superseding
// or split intent) goes to it.
import { useState } from 'react'
import { visible } from '@/content/visible'
import { cn } from '@/lib/utils'
import { useMachineOptions } from './machineOptions'
import * as calls from '../api/calls'
import { notRead, type Receipt } from '../api/client'
import { useLive } from '../api/useLive'
import { FailedRead, Placeholder } from '../app/frames'
import type { Intent, Machine, Model, Project, Size } from '../api/wire'
import { go } from '../app/route'
import { ActDialog, Choice, Field, ModelField, SizeField, harnessNames } from './forms'
import { pickedIntent } from './sources'
import { useProjectsText } from './text'
import type { Act } from './words'

/** The id an intent write answered: of the intent read back, or of the one written. */
function intentOf(r: Receipt<{ intent: Intent }>): string | null {
  if (notRead(r)) return typeof r.written.intent === 'string' ? r.written.intent : null
  return r.intent.id
}

/**
 * W1: add a project (its title, its manager's and teamleads' harness and model).
 * The harnesses are the machines' (R3), read here: until they are read, or when the read
 * failed, the dialog says so in their place, never "no harness".
 */
export function AddProject({ open, onOpenChange }: { open: boolean; onOpenChange: (o: boolean) => void }) {
  const { t } = useProjectsText()
  const machines = useLive(open ? 'add-project:machines' : null, ['projects', 'agents'], calls.machines)
  const [title, setTitle] = useState('')
  const [pickedManager, setManager] = useState<Model>()
  const [pickedLead, setLead] = useState<Model>()
  // The manager starts here. A teamlead may run on another machine at delegation (W12).
  const items = machines.data?.items ?? []
  const here = items.find(m => m.id === machines.data?.this)
  const local = harnessNames(here ? [here] : [])
  const all = harnessNames(items)
  const first = { harness: local[0] ?? '', model: null }
  const manager = pickedManager && local.includes(pickedManager.harness) ? pickedManager : first
  const lead = pickedLead && all.includes(pickedLead.harness) ? pickedLead : first
  return (
    <ActDialog
      open={open}
      onOpenChange={onOpenChange}
      title={t('w1.title')}
      ask={here && t(first.harness ? 'w1.ready' : 'w1.noHarness', { machine: here.name })}
      submit={t('w1.submit')}
      disabled={!title.trim() || !manager.harness || !lead.harness}
      onSubmit={async () => {
        const r = await calls.addProject({ title: title.trim(), manager, lead })
        const id = notRead(r) ? (r.written.project as string) : r.project.id
        go({ kind: 'project', project: id })
      }}
    >
      <Field label={t('form.title')} value={title} onChange={setTitle} required />
      {machines.data === undefined ? (
        machines.error !== undefined ? <FailedRead error={machines.error} retry={machines.retry} /> : <Placeholder rows={2} />
      ) : first.harness ? (
        <>
          <ModelField label={t('form.manager')} value={manager} onChange={setManager} harnesses={local} />
          <ModelField label={t('form.lead')} value={lead} onChange={setLead} harnesses={all} />
        </>
      ) : null}
    </ActDialog>
  )
}

/** W8: a new intent in the project (title, goal, size, the teamlead's harness and model). */
export function NewIntent({ open, onOpenChange, project, machines }: { open: boolean; onOpenChange: (o: boolean) => void; project: Project; machines: Machine[] }) {
  const { t } = useProjectsText()
  const [title, setTitle] = useState('')
  const [goal, setGoal] = useState('')
  const [lead, setLead] = useState<Model>(project.lead)
  const [size, setSize] = useState<Size | null>(null)
  return (
    <ActDialog
      open={open}
      onOpenChange={onOpenChange}
      title={t('w8.title')}
      submit={t('w8.submit')}
      disabled={!title.trim() || !goal.trim()}
      onSubmit={async () => {
        const id = intentOf(await calls.addIntent(project.id, { title: title.trim(), goal: goal.trim(), size, lead }))
        if (id) go({ kind: 'intent', project: project.id, intent: id })
      }}
    >
      <Field label={t('form.title')} value={title} onChange={setTitle} required />
      <Field label={t('form.goal')} value={goal} onChange={setGoal} lines={4} required />
      <SizeField value={size} onChange={setSize} />
      <ModelField label={t('form.lead')} value={lead} saved={project.lead} onChange={setLead} harnesses={harnessNames(machines)} />
    </ActDialog>
  )
}

/**
 * W13 on a finished team. The rail already reads the machines and what the teamlead `ran`; the
 * channel needs them only here.
 */
export function ReopenDialog({ intent, machines, ran, onClose }: { intent: Intent; machines?: Machine[]; ran?: string | null; onClose: () => void }) {
  const { t } = useProjectsText()
  const read = useLive(machines ? null : 'reopen:machines', ['projects', 'agents'], () => calls.machines())
  const lead = useLive(ran === undefined ? `reopen:lead:${intent.id}` : null, ['work', 'agents'], life => pickedIntent(intent.id, life))
  const reading = ran === undefined && lead.data === undefined && lead.error === undefined
  const goesOn = intent.lead.harness === (ran ?? lead.data?.harness ?? intent.lead.harness)
  const items = machines ?? read.data?.items
  const original = items?.find(m => m.id === intent.machine)
  const options = useMachineOptions(items ?? [], intent.lead.harness, intent.machine, true)
  const [choice, setChoice] = useState<string>()
  const picked = options.find(o => o.value === (choice ?? intent.machine))
  const other = picked && picked.value !== intent.machine
  const machine = visible(original?.name ?? '')
  return (
    <ActDialog
      open
      onOpenChange={open => !open && onClose()}
      title={t('reopen.title', { name: `i${intent.no}` })}
      ask={t('reopen.ask')}
      submit={t('reopen.submit')}
      disabled={!picked || picked.disabled}
      onSubmit={() => calls.startTeamAgain(intent.id, { reopen: other ? { machine: picked.value } : {} })}
    >
      {items === undefined || reading ? (
        read.error !== undefined ? <FailedRead error={read.error} retry={read.retry} /> : <Placeholder rows={2} />
      ) : (
        <>
          {original?.state === 'removed' && <p className="text-sm wrap-anywhere">{t('reopen.removed', { machine })}</p>}
          <Choice key={picked ? 'picked' : 'empty'} label={t('form.machine')} value={picked?.value ?? ''} onChange={setChoice} options={options} placeholder={t('form.pickMachine')} />
          {picked && !other && <p className={cn('text-sm wrap-anywhere', !goesOn && 'text-hold-ink')}>{t(goesOn ? 'reopen.same' : 'reopen.harness')}</p>}
          {other && (
            <div className="space-y-1 text-sm wrap-anywhere">
              <p className="text-hold-ink">{t('reopen.other')}</p>
              {original?.state === 'active' && <p className="text-ink-2">{t('w2a.stays', { machine })}</p>}
            </div>
          )}
        </>
      )}
    </ActDialog>
  )
}

/**
 * One of a picked intent's actions (W9, W10, W12 to W17), as its dialog. `ran`: the harness its
 * teamlead's last start ran, whose conversation it is; null when it never started.
 */
export function IntentAct({ act, onClose, intent, machines, ran }: { act: Act; onClose: () => void; intent: Intent; machines: Machine[]; ran?: string | null }) {
  const { t } = useProjectsText()
  const open = true
  const onOpenChange = (o: boolean) => {
    if (!o) onClose()
  }
  // The edit's fields as the intent has them now, but for those changed here; one put back to what the
  // intent has is not changed. What another tab or an agent writes meanwhile is shown, never sent back.
  const now = { title: intent.title, goal: intent.goal, size: intent.size, brief: intent.brief ?? '', findings: intent.findings }
  const [own, setOwn] = useState<Partial<typeof now>>({})
  const form = { ...now, ...own }
  const change = <K extends keyof typeof now>(k: K) => (v: (typeof now)[K]) => setOwn(({ [k]: _, ...rest }) => (v === now[k] ? rest : { ...rest, [k]: v }) as Partial<typeof now>)
  const [title, setTitle] = useState('')
  const [goal, setGoal] = useState('')
  const [lead, setLead] = useState<Model>(intent.lead)
  const [note, setNote] = useState('')
  const options = useMachineOptions(machines, intent.lead.harness)
  const [machine, setMachine] = useState('')
  const hs = harnessNames(machines)
  const name = `i${intent.no}`
  const common = { open, onOpenChange }
  switch (act) {
    case 'edit':
      return (
        <ActDialog {...common} title={t('w9.title', { name })} submit={t('form.save')} disabled={!form.title.trim() || !form.goal.trim()} onSubmit={async () => {
          // A field is sent only when it was changed here and what would be sent is not what the intent has now.
          const sent = { ...form, title: form.title.trim(), goal: form.goal.trim() }
          const edit = Object.fromEntries(Object.entries(sent).filter(([k, v]) => k in own && v !== now[k as keyof typeof now]))
          if (Object.keys(edit).length > 0) await calls.editIntent(intent.id, edit)
        }}>
          <Field label={t('form.title')} value={form.title} onChange={change('title')} required />
          <Field label={t('form.goal')} value={form.goal} onChange={change('goal')} lines={4} required />
          <SizeField value={form.size} onChange={change('size')} />
          <Field label={t('form.brief')} value={form.brief} onChange={change('brief')} lines={4} />
          <Choice label={t('form.decider')} value={form.findings} onChange={change('findings')} options={(['teamlead', 'user'] as const).map(d => ({ value: d, label: t(`form.deciders.${d}`) }))} />
        </ActDialog>
      )
    case 'lead': {
      // Its machine's, once it has one; one removed is left at the reopening, for any other, and
      // the conversation with it.
      const own = machines.filter(m => m.id === intent.machine && m.state === 'active')
      const started = intent.state !== 'draft' && ran !== null
      const goesOn = started && own.length > 0 && lead.harness === (ran ?? intent.lead.harness)
      return (
        <ActDialog {...common} title={t('w10.title', { name })} submit={t('form.save')} disabled={!lead.harness} onSubmit={() => calls.setLead(intent.id, lead)}>
          <ModelField label={t('form.lead')} value={lead} saved={intent.lead} onChange={setLead} harnesses={own.length > 0 ? harnessNames(own) : hs} noModel={goesOn ? t('w10.noModel') : undefined} />
          {started && (
            <p className={cn('text-sm wrap-anywhere', !goesOn && 'text-hold-ink')}>{t(!goesOn ? 'w10.other' : lead.model === null ? 'w10.sameModel' : 'w10.same')}</p>
          )}
        </ActDialog>
      )
    }
    case 'delegate': {
      const picked = options.find(o => o.value === machine && !o.disabled)
      return (
        <ActDialog
          {...common}
          title={t('w12.title', { name })}
          ask={picked ? t('w12.ask', { name, machine: picked.label }) : undefined}
          submit={t('w12.submit')}
          disabled={!picked}
          onSubmit={() => calls.delegate(intent.id, { machine })}
        >
          <Choice label={t('form.machine')} value={machine} onChange={setMachine} options={options} placeholder={t('form.pickMachine')} />
        </ActDialog>
      )
    }
    case 'start_again':
      // W13 asks nothing: the row's own button (IntentRow), in place.
      return null
    case 'reopen':
      return <ReopenDialog intent={intent} machines={machines} ran={ran} onClose={onClose} />
    case 'abandon':
      return (
        <ActDialog {...common} title={t('w14.title', { name })} ask={t('w14.ask', { name })} submit={t('w14.submit')} danger onSubmit={() => calls.abandon(intent.id, note.trim() ? { note: note.trim() } : {})}>
          <Field label={t('form.note')} value={note} onChange={setNote} lines={3} />
        </ActDialog>
      )
    case 'supersede':
      return (
        <ActDialog
          {...common}
          title={t('w15.title', { name })}
          ask={t('w15.ask', { name })}
          submit={t('w15.submit')}
          disabled={!title.trim() || !goal.trim()}
          onSubmit={async () => {
            const r = await calls.supersede(intent.id, { title: title.trim(), goal: goal.trim(), lead, note: note.trim() || undefined })
            const id = notRead(r) ? (r.written.intent as string) : r.intent.id
            if (id) go({ kind: 'intent', project: intent.project, intent: id })
          }}
        >
          <Field label={t('form.title')} value={title} onChange={setTitle} required />
          <Field label={t('form.goal')} value={goal} onChange={setGoal} lines={4} required />
          <ModelField label={t('form.lead')} value={lead} saved={intent.lead} onChange={setLead} harnesses={hs} />
          <Field label={t('form.note')} value={note} onChange={setNote} lines={2} />
        </ActDialog>
      )
    case 'split':
      return (
        <ActDialog
          {...common}
          title={t('w16.title', { name })}
          submit={t('w16.submit')}
          disabled={!title.trim() || !goal.trim()}
          onSubmit={async () => {
            const id = intentOf(await calls.split(intent.id, { title: title.trim(), goal: goal.trim(), lead }))
            if (id) go({ kind: 'intent', project: intent.project, intent: id })
          }}
        >
          <Field label={t('form.title')} value={title} onChange={setTitle} required />
          <Field label={t('form.goal')} value={goal} onChange={setGoal} lines={4} required />
          <ModelField label={t('form.lead')} value={lead} saved={intent.lead} onChange={setLead} harnesses={hs} />
        </ActDialog>
      )
    case 'done':
      return (
        <ActDialog {...common} title={t('w17.title', { name })} submit={t('w17.submit')} onSubmit={() => calls.done(intent.id, note.trim() ? { note: note.trim() } : {})}>
          <Field label={t('form.note')} value={note} onChange={setNote} lines={3} />
        </ActDialog>
      )
  }
}
