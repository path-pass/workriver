// A project's settings (page.md 4, level two's "⋯"; W2, W2a, W3, W5): its title, its manager's and
// teamleads' default harness and model, and whether a merge needs the user's yes; its repositories
// (add, edit the source, remove: asks once); archive (asks once). Each is its own write, one at a
// time, its refusal in place (api/act.ts). Starting the manager again is not here: it is the
// manager's line's. The repositories are an addition of the project's read (R2a): when the answer
// leaves them out, nothing of them is drawn (rule 1).
import { useState, type ReactNode } from 'react'
import { visible } from '@/content/visible'
import { Button } from '@/ui/primitives/button'
import { Dialog, DialogContent, DialogHeader, DialogTitle } from '@/ui/primitives/dialog'
import { Switch } from '@/ui/primitives/switch'
import { useAct } from '../api/act'
import * as calls from '../api/calls'
import type { ProjectReceipt } from '../api/calls'
import { notRead } from '../api/client'
import type { Agent, Machine, Model, Project, Repository, Source } from '../api/wire'
import { useLive } from '../api/useLive'
import { FailedRead, Placeholder, RefusalLine } from '../app/frames'
import { ActDialog, changed, Choice, Field, ModelField, harnessNames } from './forms'
import { useMachineOptions } from './machineOptions'
import { tick } from './sources'
import { useProjectsText } from './text'

type Placement = { project: Project; machines: Machine[]; manager: Pick<Agent, 'machine' | 'state' | 'move_automatic' | 'stopped_on'> }

/** `began`: when the read of `project` began, by the page's count (sources.ts). */
export function ProjectSettings({ project, began, machines, manager, open, onOpenChange }: Placement & { began: number; open: boolean; onOpenChange: (o: boolean) => void }) {
  const { t } = useProjectsText()
  // What the last save of whose yes a merge needs recorded, and when it was answered by the same count. It is
  // shown until a read that began later: one under way then may still say what was before, and the next may fail.
  const [saved, setSaved] = useState<{ at: number; yes: Project['merge_yes'] }>()
  // One save at a time, on or off, also once the question or the settings it was sent from are closed.
  const [saving, setSaving] = useState(false)
  const save = async (sent: Project['merge_yes'], answer: Promise<ProjectReceipt>) => {
    setSaving(true)
    try {
      const now = await answer
      // Written, and not read back: it is what was sent.
      setSaved({ at: tick(), yes: notRead(now) ? sent : now.project.merge_yes })
    } finally {
      setSaving(false)
    }
  }
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent closeLabel={t('form.close')} className="max-h-[85vh] max-w-lg overflow-y-auto">
        <DialogHeader>
          <DialogTitle>{t('settings.title', { project: visible(project.title) })}</DialogTitle>
        </DialogHeader>
        {open && (
          <div className="flex flex-col gap-5">
            <General project={project} machines={machines}>
              <MergeYes project={project.id} yes={saved && saved.at > began ? saved.yes : project.merge_yes} saving={saving} save={save} />
            </General>
            <ManagerMachine key={manager.machine} project={project} machines={machines} manager={manager} />
            <Repositories project={project} machines={machines} />
            <Archive project={project} onDone={() => onOpenChange(false)} />
          </div>
        )}
      </DialogContent>
    </Dialog>
  )
}

/** W2: title, the defaults of manager and teamleads. */
function General({ project, machines, children }: { project: Project; machines: Machine[]; children: ReactNode }) {
  const { t } = useProjectsText()
  // As it opened, and then as it was last saved here: it stays open after a save.
  const [was, setWas] = useState({ title: project.title, manager: project.manager, lead: project.lead })
  const [title, setTitle] = useState(was.title)
  const [manager, setManager] = useState<Model>(was.manager)
  const [lead, setLead] = useState<Model>(was.lead)
  const w = useAct()
  const all = harnessNames(machines)
  const save = async () => {
    const now = { title: title === was.title ? title : title.trim(), manager, lead }
    const edit = changed(was, now)
    const ok = await w.run(async () => {
      if (Object.keys(edit).length > 0) await calls.editProject(project.id, edit)
    })
    if (ok) setWas(now)
  }
  return (
    <section className="flex flex-col gap-3" aria-label={t('settings.general')}>
      <h3 className="text-sm font-[650]">{t('settings.general')}</h3>
      <Field label={t('form.title')} value={title} onChange={setTitle} required />
      <ModelField label={t('form.manager')} value={manager} saved={was.manager} onChange={setManager} harnesses={all} />
      <ModelField label={t('form.lead')} value={lead} saved={was.lead} onChange={setLead} harnesses={all} />
      {w.error !== null && <RefusalLine error={w.error} />}
      <div>
        <Button size="sm" disabled={w.busy || !title.trim()} onClick={() => void save()}>
          {t('form.save')}
        </Button>
      </div>
      {children}
    </section>
  )
}

/** W2, by the press: whether a merge needs the user's yes, as it is recorded. Turning it off asks once: a merge cannot be taken back. */
function MergeYes({ project, yes, saving, save }: { project: string; yes: Project['merge_yes']; saving: boolean; save: (sent: Project['merge_yes'], answer: Promise<ProjectReceipt>) => Promise<void> }) {
  const { t } = useProjectsText()
  const [asking, setAsking] = useState(false)
  const w = useAct()
  const on = yes === 'user'
  return (
    <div className="flex flex-col gap-1">
      <label className="flex items-center justify-between gap-3 text-sm">
        <span>{t('settings.mergeYes.label')}</span>
        <Switch checked={on} disabled={saving} onCheckedChange={yes => (yes ? void w.run(() => save('user', calls.editProject(project, { merge_yes: 'user' }))) : setAsking(true))} />
      </label>
      <p className="text-xs text-ink-2">{t(on ? 'settings.mergeYes.on' : 'settings.mergeYes.off')}</p>
      {w.error !== null && <RefusalLine error={w.error} />}
      {asking && (
        <ActDialog
          open
          onOpenChange={o => !o && setAsking(false)}
          title={t('settings.mergeYes.title')}
          ask={t('settings.mergeYes.off')}
          submit={t('settings.mergeYes.submit')}
          onSubmit={() => save('none', calls.editProject(project, { merge_yes: 'none' }))}
        />
      )}
    </div>
  )
}

/** W2a uses the saved programme. Editing the defaults above is a separate act. */
function ManagerMachine({ project, manager, machines }: Placement) {
  const { t } = useProjectsText()
  const [open, setOpen] = useState(false)
  const [target, setTarget] = useState('')
  const options = useMachineOptions(machines, project.manager.harness, manager.machine)
  const source = machines.find(m => m.id === manager.machine)?.name ?? manager.machine
  const left = visible(manager.stopped_on ?? source ?? '')
  const picked = options.find(o => o.value === target && !o.disabled)
  const allowed = manager.move_automatic !== undefined
  return (
    <section className="flex flex-col gap-2" aria-label={t('w2a.title')}>
      <h3 className="text-sm font-[650]">{t('w2a.title')}</h3>
      <div className="flex items-center justify-between gap-2">
        <span className="min-w-0 truncate text-sm">{visible(source ?? '')}</span>
        <Button size="xs" variant="outline" disabled={!allowed} onClick={() => setOpen(true)}>{t('w2a.change')}</Button>
      </div>
      {!allowed && <p className="text-xs text-ink-2">{t('w2a.wait')}</p>}
      {open && allowed && (
        <ActDialog
          open
          onOpenChange={o => { setOpen(o); setTarget('') }}
          title={t('w2a.title')}
          submit={t('w2a.submit')}
          disabled={!picked}
          onSubmit={() => calls.moveManager(project.id, target)}
        >
          <Choice label={t('form.machine')} value={target} onChange={setTarget} options={options} placeholder={t('form.pickMachine')} />
          {picked && (
            <div className="flex flex-col gap-2 text-sm wrap-anywhere" aria-live="polite">
              <p>{t('w2a.ask', { machine: visible(picked.label) })}</p>
              <p>{t(manager.move_automatic ? 'w2a.automatic' : 'w2a.manual')}</p>
              {manager.state === 'stopped' && <p>{t('w2a.processes', { machine: left })}</p>}
              <p className="text-ink-2">{t('w2a.stays', { machine: left })}</p>
            </div>
          )}
        </ActDialog>
      )}
    </section>
  )
}

/** W3: the project's repositories, when the project's read carries them. */
function Repositories({ project, machines }: { project: Project; machines: Machine[] }) {
  const live = useLive(`repositories:${project.id}`, ['projects'], () => calls.project(project.id).then(r => ({ repositories: r.repositories })))
  if (live.error !== undefined && live.data === undefined) return <FailedRead error={live.error} retry={live.retry} />
  if (live.data === undefined) return <Placeholder rows={2} />
  // absent-part never made up: an answer without them (rule 1) draws no part at all.
  if (live.data.repositories === undefined) return null
  return <RepositoryList project={project} machines={machines} repositories={live.data.repositories} />
}

function RepositoryList({ project, machines, repositories }: { project: Project; machines: Machine[]; repositories: Repository[] }) {
  const { t } = useProjectsText()
  const [adding, setAdding] = useState(false)
  const [editing, setEditing] = useState<Repository | null>(null)
  const [removing, setRemoving] = useState<Repository | null>(null)
  const active = repositories.filter(r => r.state === 'active')
  return (
    <section className="flex flex-col gap-2" aria-label={t('settings.repositories')}>
      <div className="flex items-center justify-between">
        <h3 className="text-sm font-[650]">{t('settings.repositories')}</h3>
        <Button size="xs" variant="outline" onClick={() => setAdding(true)}>
          {t('w3.add')}
        </Button>
      </div>
      {active.length === 0 ? (
        <p className="text-xs text-ink-2">{t('settings.noRepositories')}</p>
      ) : (
        <ul className="flex flex-col gap-1">
          {active.map(r => (
              <li key={r.id} className="flex items-center gap-2 rounded-sm border border-line px-2.5 py-1.5 text-sm" data-repository={r.name}>
                <span className="font-[600]">{visible(r.name)}</span>
                <span className="min-w-0 flex-1 truncate font-mono text-xs text-ink-2">{visible(sourceText(r.source, machines))}</span>
                <Button size="xs" variant="ghost" onClick={() => setEditing(r)}>
                  {t('w3.edit')}
                </Button>
                <Button size="xs" variant="ghost" onClick={() => setRemoving(r)}>
                  {t('w3.remove')}
                </Button>
              </li>
          ))}
        </ul>
      )}
      {adding && <RepositoryForm project={project} machines={machines} onClose={() => setAdding(false)} />}
      {editing && <RepositoryForm project={project} machines={machines} repository={editing} onClose={() => setEditing(null)} />}
      {removing && (
        <ActDialog
          open
          onOpenChange={o => !o && setRemoving(null)}
          title={t('w3.removeTitle', { name: removing.name })}
          ask={t('w3.removeAsk', { name: removing.name })}
          submit={t('w3.remove')}
          danger
          onSubmit={() => calls.removeRepository(removing.id)}
        />
      )}
    </section>
  )
}

function sourceText(s: Source, machines: Machine[]): string {
  return s.kind === 'remote' ? s.url : `${machines.find(m => m.id === s.machine)?.name ?? s.machine}:${s.path}`
}

function RepositoryForm({ project, machines, repository, onClose }: { project: Project; machines: Machine[]; repository?: Repository; onClose: () => void }) {
  const { t } = useProjectsText()
  const [name, setName] = useState(repository?.name ?? '')
  const [kind, setKind] = useState<'remote' | 'local'>(repository?.source.kind ?? 'remote')
  const [url, setUrl] = useState(repository?.source.kind === 'remote' ? repository.source.url : '')
  const [path, setPath] = useState(repository?.source.kind === 'local' ? repository.source.path : '')
  const [machine, setMachine] = useState(repository?.source.kind === 'local' ? repository.source.machine : '')
  const source: Source = kind === 'remote' ? { kind, url: url.trim() } : { kind, path: path.trim(), machine }
  const ready = (repository || name.trim()) && (kind === 'remote' ? url.trim() : path.trim() && machine)
  return (
    <ActDialog
      open
      onOpenChange={o => !o && onClose()}
      title={repository ? t('w3.editTitle', { name: repository.name }) : t('w3.addTitle')}
      submit={repository ? t('form.save') : t('w3.add')}
      disabled={!ready}
      onSubmit={() => (repository ? calls.editRepository(repository.id, { source }) : calls.addRepository(project.id, { name: name.trim(), source }))}
    >
      {!repository && <Field label={t('form.name')} value={name} onChange={setName} required />}
      <Choice label={t('w3.kind')} value={kind} onChange={setKind} options={[{ value: 'remote', label: t('w3.remote') }, { value: 'local', label: t('w3.local') }]} />
      {kind === 'remote' ? (
        <Field label={t('w3.url')} value={url} onChange={setUrl} required />
      ) : (
        <>
          <Choice label={t('form.machine')} value={machine} onChange={setMachine} options={machines.filter(m => m.state === 'active').map(m => ({ value: m.id, label: m.name }))} placeholder={t('form.pickMachine')} />
          <Field label={t('w3.path')} value={path} onChange={setPath} required />
        </>
      )}
    </ActDialog>
  )
}

/** W5: archive the project, asked once. */
function Archive({ project, onDone }: { project: Project; onDone: () => void }) {
  const { t } = useProjectsText()
  const [asking, setAsking] = useState(false)
  return (
    <section className="flex items-center justify-between gap-3 border-t border-line pt-4">
      <p className="text-xs text-ink-2">{t('w5.lead')}</p>
      <Button size="sm" variant="destructive" onClick={() => setAsking(true)}>
        {t('w5.submit')}
      </Button>
      {asking && (
        <ActDialog
          open
          onOpenChange={o => !o && setAsking(false)}
          title={t('w5.title', { project: project.title })}
          ask={t('w5.ask', { project: project.title })}
          submit={t('w5.submit')}
          danger
          onSubmit={async () => {
            await calls.archiveProject(project.id)
            onDone()
          }}
        />
      )}
    </section>
  )
}
