// The findings put off in a project, the to-dos' last group (page.md 6.1, task-panel.md 2.11): of
// the present page's attention/Backlog.tsx. By the intent they are of; the user picks several and
// has them done together, one message to that intent's teamlead, or drops them with a reason (W37).
// What comes or goes meanwhile moves no box: it waits behind "N new", or stays and says so.
import { useState } from 'react'
import { visible } from '@/content/visible'
import { ExternalChip } from '@/content/Chips'
import { contentLang } from '@/i18n'
import { Icon } from '@/ui/Icon'
import { Tip } from '@/ui/Tip'
import { Button } from '@/ui/primitives/button'
import { useAct } from '../api/act'
import * as calls from '../api/calls'
import { notRead } from '../api/client'
import { useLive } from '../api/useLive'
import type { PutOff as Item } from '../api/wire'
import { FailedRead, Placeholder, RefusalLine } from '../app/frames'
import { go } from '../app/route'
import { useMinute } from '../lib/clock'
import { useKept } from '../lib/kept'
import { useProjectsText } from './text'

const id = (i: Item) => i.finding.id

export function PutOff({ project }: { project: string }) {
  const { t, waited, when } = useProjectsText()
  const live = useLive(`put-off:${project}`, ['work', 'projects'], () => calls.putOff(project))
  const kept = useKept(live.data?.items, id)
  const act = useAct()
  const [picked, setPicked] = useState<string[]>([])
  const [dropping, setDropping] = useState(false)
  const [reason, setReason] = useState('')
  const [sent, setSent] = useState('')
  useMinute(kept.shown.length > 0)
  const chosen = kept.shown.filter(s => !s.settled && picked.includes(id(s.row))).map(s => s.row)
  const theirs = [...new Map(chosen.map(i => [i.intent, i])).values()]
  const blocked = theirs.length > 1 ? t('putOff.oneIntent')
    : chosen.some(i => i.finding.state === 'scheduled') ? t('putOff.already')
    : chosen.some(i => !i.takes) ? t('putOff.notUnderWay', { intent: `i${theirs[0]!.no}` }) : ''
  const done = (said: string) => { setPicked([]); setDropping(false); setReason(''); setSent(said) }
  const ids = chosen.map(id)
  const together = () => void act.run(() => calls.doTogether(ids)).then(r => { if (r !== null) done(t(notRead(r.value) || r.value.sent ? 'putOff.sent' : 'putOff.sentBefore', { intent: `i${theirs[0]!.no}` })) })
  const drop = () => void act.run(() => calls.dropFindings(ids, reason.trim())).then(r => {
    if (r === null) return
    ids.forEach(k => kept.own(k, 'goes'))
    done('')
  })
  const groups = [...new Map(kept.shown.map(s => [s.first.intent, s.first])).values()]
  return (
    <section className="mt-4 flex flex-col gap-3" aria-labelledby="put-off" data-put-off="">
      <div className="flex items-baseline gap-2">
        <h2 id="put-off" className="text-sm font-[650]">{t('putOff.title')}</h2>
        <span className="text-xs text-ink-2">{t('putOff.lead')}</span>
        {kept.came.length > 0 && <button type="button" className="ml-auto text-xs text-ink underline underline-offset-2" data-fresh="" onClick={kept.again}>{t('putOff.fresh', { count: kept.came.length })}</button>}
      </div>
      {live.data === undefined && (live.error !== undefined ? <FailedRead error={live.error} retry={live.retry} /> : <Placeholder rows={2} />)}
      {live.data !== undefined && !kept.shown.length && <p className="text-sm text-ink-2">{t('putOff.none')}</p>}
      {groups.map(g => (
        <section key={g.intent} aria-label={`i${g.no} ${visible(g.title)}`}>
          <h3 className="mb-1 px-2.5 text-xs font-semibold text-ink-2"><span className="font-mono">i{g.no}</span> <span lang={contentLang(g.title)}>{visible(g.title)}</span></h3>
          {kept.shown.filter(s => s.first.intent === g.intent).map(({ row: i, settled }) => {
            const f = i.finding
            return (
              <label key={f.id} className="brow" data-finding={f.id}>
                <input
                  type="checkbox"
                  aria-label={`${i.name} ${f.name}`}
                  disabled={settled || act.busy}
                  checked={!settled && picked.includes(f.id)}
                  onChange={e => { setSent(''); act.clear(); setPicked(p => (e.target.checked ? [...p, f.id] : p.filter(k => k !== f.id))) }}
                />
                <span className="min-w-0 flex-1">
                  <span className="flex items-baseline gap-1.5">
                    <span className="flex-none font-mono text-xs font-semibold">{f.level.toUpperCase()}</span>
                    <button type="button" className="min-w-0 text-left wrap-anywhere hover:underline" onClick={e => { e.preventDefault(); go({ kind: 'intent', project, intent: i.intent, task: f.task, finding: f.id }) }} lang={contentLang(f.text)}>{visible(f.text)}</button>
                  </span>
                  <span className="flex flex-wrap items-center gap-x-1.5 text-xs text-ink-2">
                    <span className="font-mono">{i.name} {f.name}</span>
                    {settled ? <span className="font-semibold">{t('putOff.settled')}</span>
                      : f.state === 'scheduled' && <span className="flex items-center gap-0.5"><Icon name="later" className="size-3" />{t('putOff.scheduled')}</span>}
                    <ExternalChip ext={f.external ?? undefined} />
                    {f.decided_at && <Tip text={when(Date.parse(f.decided_at))}><span className="age ml-auto">{waited(Date.parse(f.decided_at))}</span></Tip>}
                  </span>
                  {f.decided_note && <span className="mt-0.5 block text-xs whitespace-pre-line text-ink-2 wrap-anywhere" lang={contentLang(f.decided_note)}>{visible(f.decided_note)}</span>}
                </span>
              </label>
            )
          })}
        </section>
      ))}
      {sent && <p role="status" className="px-2.5 text-xs text-ink-2">{sent}</p>}
      {chosen.length > 0 && (
        <div className="sticky bottom-0 flex flex-col gap-2 border-t border-line bg-surface px-2.5 pt-2 pb-3" data-put-off-acts="">
          <span className="text-xs text-ink-2">{t('putOff.selected', { count: chosen.length })}</span>
          {blocked && <p className="text-xs text-you-ink">{blocked}</p>}
          {act.error !== null && <RefusalLine error={act.error} />}
          {dropping ? (
            <form className="flex flex-col gap-1.5" onSubmit={e => { e.preventDefault(); if (reason.trim()) drop() }}>
              <input className="rounded-sm border border-line bg-surface px-2 py-1 text-sm" autoFocus value={reason} onChange={e => setReason(e.target.value)} placeholder={t('putOff.dropReason')} aria-label={t('putOff.dropReason')} />
              <div className="flex gap-1.5">
                <Button type="submit" size="sm" variant="outline" disabled={act.busy || !reason.trim()}>{t('putOff.dropConfirm', { count: chosen.length })}</Button>
                <Button type="button" size="sm" variant="ghost" onClick={() => setDropping(false)}>{t('form.cancel')}</Button>
              </div>
            </form>
          ) : (
            <div className="flex gap-1.5">
              <Button size="sm" disabled={act.busy || !!blocked} onClick={together}>{t('putOff.together')}</Button>
              <Button size="sm" variant="ghost" onClick={() => setDropping(true)}>{t('putOff.drop')}</Button>
            </div>
          )}
        </div>
      )}
    </section>
  )
}
