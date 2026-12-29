// The strip of a picked line under the key (page.md 5.1): what it is for, its branch and base, who
// ended it, when and why, what it was closed with; and the user's own end of it (W41). What comes
// while the line is picked changes no height here, so nothing under it moves (page.md 10): an end is
// one cut line in the place of the button, whole with its handoff once the line is picked again.
import { useState } from 'react'
import { cn } from '@/lib/utils'
import { visible } from '@/content/visible'
import { contentLang } from '@/i18n'
import { Button } from '@/ui/primitives/button'
import * as calls from '../api/calls'
import type { Line } from '../api/wire'
import { ActDialog, Field } from '../projects/forms'
import { Handoff } from './Handoff'
import { useIntentText } from './text'

/** `ends`: whether the user can end a line of this intent now: it is under way and its team works. */
export function PickedLine({ project, line, ends }: { project: string; line: Line; ends: boolean }) {
  const { t } = useIntentText()
  const [first] = useState(line)
  const [ending, setEnding] = useState(false)
  // The end it was picked with stands below, whole, with its handoff; when the line is opened again their room stays.
  const same = line.ended?.at === first.ended?.at
  const from = visible([line.branch, line.base].filter(Boolean).join(' ← '))
  return (
    <>
      <div className="flex max-h-[40%] flex-none flex-col gap-1 overflow-y-auto border-b border-line px-5 py-2 text-xs text-ink-2" data-picked-line={line.id}>
        <div className="flex h-6 items-center gap-2">
          <b className="max-w-1/2 flex-none truncate font-semibold text-ink" lang={contentLang(line.title)} title={visible(line.title)}>{visible(line.title)}</b>
          {line.branch && <span className="min-w-0 truncate font-mono" title={from}>{from}</span>}
          <span className="ml-auto" />
          {line.ended ? !same && <Ended {...line.ended} className="min-w-0 truncate" /> : ends && <Button type="button" variant="ghost" size="xs" className="flex-none rounded-sm" onClick={() => setEnding(true)} data-end-line="">{t('line.end')}</Button>}
        </div>
        {first.purpose && <p className="whitespace-pre-line wrap-anywhere text-ink" lang={contentLang(first.purpose)}>{visible(first.purpose)}</p>}
        {first.ended && <Ended {...first.ended} className={cn('whitespace-pre-line wrap-anywhere', !same && 'invisible')} />}
      </div>
      {first.handoff && <div className={cn('contents', !same && 'invisible')}><Handoff project={project} message={first.handoff} of="line" /></div>}
      {ending && <EndLine line={line} over={line.state !== 'open' ? t('line.over') : ends ? null : t('task.late.team')} onClose={() => setEnding(false)} />}
    </>
  )
}

/** Who ended it (an agent that did is its teamlead: permissions.md T3), when, and why. */
function Ended({ by, at, why, className }: NonNullable<Line['ended']> & { className: string }) {
  const { t, when } = useIntentText()
  const who = t(by === 'user' ? 'line.endedByYou' : 'line.endedByLead', { when: when(Date.parse(at)) })
  return (
    <span className={className} title={why && visible(why)} data-ended="">
      {who}{why && <> · <span lang={contentLang(why)}>{visible(why)}</span></>}
    </span>
  )
}

/** W41: the user ends a line, with why; the teamlead is told. */
function EndLine({ line, over, onClose }: { line: Line; over: string | null; onClose: () => void }) {
  const { t } = useIntentText()
  const [why, setWhy] = useState('')
  return (
    <ActDialog open onOpenChange={o => { if (!o) onClose() }} title={t('line.endTitle', { line: line.branch ?? line.title })} ask={t('line.endAsk')} submit={t('line.endConfirm')} danger disabled={!why.trim()} invalid={over} onSubmit={() => calls.dropLine(line.id, why.trim())}>
      <Field label={t('line.why')} value={why} onChange={setWhy} lines={3} required />
    </ActDialog>
  )
}
