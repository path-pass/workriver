// W33. An automatic choice stays a search on the machine, even when
// its result fills the field. Only an edit supplies a path to execute.
import { useId, useState } from 'react'
import { Plus } from 'lucide-react'
import { visible, visibleLine } from '@/content/visible'
import { Button } from '@/ui/primitives/button'
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/ui/primitives/dialog'
import { Input } from '@/ui/primitives/input'
import { useAct } from '../api/act'
import * as calls from '../api/calls'
import type { Inspection, Machine, Program } from '../api/wire'
import { RefusalLine } from '../app/frames'
import { useProjectsText } from '../projects/text'
import { useMachinesText } from './text'

/** `onAdded`: the harnesses the user has just added. */
export function AddHarness({ machine, onAdded }: { machine: Machine; onAdded: (harnesses: string[]) => void }) {
  const { t } = useMachinesText()
  const [open, setOpen] = useState(false)
  return (
    <>
      <Button type="button" variant="outline" size="xs" data-add-harness="" onClick={() => setOpen(true)}>
        <Plus size={12} aria-hidden />
        {t('addHarness')}
      </Button>
      {open && <Programs machine={machine} onAdded={onAdded} close={() => setOpen(false)} />}
    </>
  )
}

function Programs({ machine, onAdded, close }: { machine: Machine; onAdded: (harnesses: string[]) => void; close: () => void }) {
  const { t } = useMachinesText()
  const { t: form } = useProjectsText()
  const act = useAct()
  const id = useId()
  const [choices, setChoices] = useState<Program[]>([])
  const [found, setFound] = useState<Inspection>()
  const [changed, setChanged] = useState(false)
  const [confirming, setConfirming] = useState(false)
  const ready = found && found.programs.length === choices.length && found.programs.every(p => p.version !== null)
  const check = async (programs: Program[], confirm?: string) => {
    setConfirming(!!confirm)
    setChanged(false)
    const answer = await act.run(() => calls.harnesses(machine.id, confirm ? { confirm } : { programs }))
    setConfirming(false)
    if (!answer) {
      setFound(undefined)
      return
    }
    const r = answer.value
    if (r === 'added') {
      onAdded(choices.map(c => c.harness))
      return close()
    }
    setFound(r)
    setChanged(!!confirm)
  }
  const choose = (next: Program[], edited?: string) => {
    act.clear()
    setFound(edited && found ? { ...found, programs: found.programs.filter(p => p.harness !== edited) } : undefined)
    setChanged(false)
    setChoices(next)
    if (!edited && next.length && !next.some(p => p.path !== undefined)) void check(next)
  }
  return (
    <Dialog open onOpenChange={o => !o && !confirming && close()}>
      <DialogContent className="sm:max-w-lg" closeLabel={form('form.close')} showCloseButton={!confirming}>
        <DialogHeader>
          <DialogTitle className="break-words pr-6">{t('programTitle', { name: visible(machine.name) })}</DialogTitle>
          <DialogDescription>{t('programHint')}</DialogDescription>
        </DialogHeader>
        <div className="divide-y divide-line rounded-md border border-line">
          {(['claude', 'codex'] as const).map(harness => {
            const selected = choices.find(p => p.harness === harness)
            const result = found?.programs.find(p => p.harness === harness)
            const path = (result ?? selected)?.path ?? ''
            const shown = visibleLine(path)
            return (
              <div key={harness} className="flex flex-col gap-2 p-3">
                <div className="flex items-center justify-between gap-2">
                  <label className="flex items-center gap-2 font-medium">
                    <input type="checkbox" value={harness} checked={!!selected} disabled={act.busy}
                      onChange={e => choose(e.target.checked ? [...choices, { harness }] : choices.filter(p => p !== selected))} />
                    {t(harness)}
                  </label>
                  {result?.version && <span className="min-w-0 break-all font-mono text-xs">{visible(result.version)}</span>}
                </div>
                {selected && (
                  <Input aria-label={t('programPath', { program: t(harness) })} aria-describedby={`${id}${harness}`} data-path={harness} disabled={act.busy}
                    className="font-mono text-xs" spellCheck={false} placeholder={t('pathHint')}
                    value={path}
                    onChange={e => choose(choices.map(p => p === selected ? { harness, path: e.target.value } : p), harness)} />
                )}
                {/* The field holds the path that is sent, its hidden signs with it: here they are seen. */}
                {selected && shown !== path && <p id={`${id}${harness}`} data-path-shown="" className="break-all font-mono text-xs text-ink-2">{shown}</p>}
                {result?.reason && <p className="text-xs text-ink-2" data-reason={result.reason}>{t(`reason.${result.reason}`)}</p>}
              </div>
            )
          })}
        </div>
        {act.busy && <p role="status" className="text-xs text-ink-2">{t('checking')}</p>}
        {changed && <p role="status" className="text-sm">{t('changed')}</p>}
        {act.error !== null && <RefusalLine error={act.error} />}
        <DialogFooter>
          <Button type="button" variant="ghost" data-cancel="" disabled={confirming} onClick={close}>{form('form.cancel')}</Button>
          {!ready && choices.length > 0 && (
            <Button type="button" variant="outline" data-check="" disabled={act.busy || choices.some(p => p.path === '')}
              onClick={() => void check(choices)}>{t('check')}</Button>
          )}
          <Button type="button" data-confirm="" disabled={act.busy || !ready}
            onClick={() => void check(choices, found?.request)}>{t('confirm')}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
