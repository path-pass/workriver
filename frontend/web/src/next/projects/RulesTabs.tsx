// A project's three texts of rules, a tab each (page.md 4): its version, a suggestion that
// is open above it, and the text in a field, saved for itself alone.
//
// Nothing is answered that was not read: a tab keeps the suggestion it was opened with, drawn
// against the text it was opened with, whatever the page reads meanwhile. Another one is drawn
// only when the user asks for it, and an answer names the one that is drawn.
import { useEffect, useRef, useState, type MouseEvent, type ReactNode } from 'react'
import { visible } from '@/content/visible'
import { cn } from '@/lib/utils'
import { DraftTextarea } from '@/ui/DraftField'
import { Button } from '@/ui/primitives/button'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/ui/primitives/tabs'
import { useAct } from '../api/act'
import * as calls from '../api/calls'
import { notRead, type Receipt } from '../api/client'
import type { Audience, ProjectRules, Rules } from '../api/wire'
import { RefusalLine } from '../app/frames'
import { Changes } from './Changes'
import { older, type Writing } from './rules'
import { useProjectsText } from './text'

interface Around {
  project: string
  /** An agent's name, when the page has read it. */
  who: (agent: string) => string | undefined
  onMessage: (message: string) => void
}

export function RulesTabs({ rules, at = 'everyone', writing, ...around }: Around & { rules: ProjectRules; at?: Audience; writing: (project: string, audience: Audience) => Writing }) {
  const { t } = useProjectsText()
  const { project } = around
  const [tab, setTab] = useState(at)
  const [opened, setOpened] = useState<readonly Audience[]>([at])
  // What a write of this window answered holds until the page's next read.
  const [wrote, setWrote] = useState<{ over: ProjectRules; now: ProjectRules } | null>(null)
  const now = wrote?.over === rules ? wrote.now : rules
  const pick = (a: Audience) => {
    setTab(a)
    setOpened(o => (o.includes(a) ? o : [...o, a]))
  }
  return (
    <Tabs value={tab} onValueChange={a => pick(a as Audience)} className="min-h-0 flex-1 gap-3">
      <TabsList variant="line" className="w-full flex-none flex-wrap justify-start group-data-[orientation=horizontal]/tabs:h-auto">
        {now.items.map(r => {
          const marks = [
            { key: 'suggested', on: r.suggestion !== null, ink: 'text-you-ink' },
            { key: 'unsaved', on: writing(project, r.audience).draft !== null, ink: 'text-ink-2' },
          ] as const
          const say = (on: boolean) => marks.filter(m => m.on === on).map(m => <span key={m.key} className={cn('text-xs font-normal whitespace-nowrap', m.ink)}>· {t(`rules.${m.key}`)}</span>)
          return (
            // Beside a tab, unseen, the words it does not say now: it grows into their room and moves no other.
            <div key={r.audience} className="flex h-7 flex-none items-center gap-1.5">
              <TabsTrigger value={r.audience} className="flex-none">
                {t(`rules.tabs.${r.audience}`)}
                {say(true)}
              </TabsTrigger>
              <span className="invisible contents">{say(false)}</span>
            </div>
          )
        })}
      </TabsList>
      {/* One that was opened stays, unseen: what is drawn in it, and an answer on its way, are its own. */}
      {now.items.filter(r => opened.includes(r.audience)).map(r => (
        <TabsContent key={r.audience} value={r.audience} forceMount hidden={r.audience !== tab} className="min-h-0 overflow-y-auto">
          <Text now={r} most={now.most} writing={writing(project, r.audience)} wrote={n => setWrote({ over: rules, now: n })} {...around} />
        </TabsContent>
      ))}
    </Tabs>
  )
}

/** The answers to a suggestion. `off`: it is answered no more, but can still be edited; `busy`: nothing can. `children`: beside them, so that nothing below moves when it comes. */
export function SuggestionButtons({ answer, off, busy, onEdit, children }: { answer: (accept: boolean) => void; off: boolean; busy: boolean; onEdit: () => void; children?: ReactNode }) {
  const { t } = useProjectsText()
  // The second click of a double click was aimed at what was here before.
  const press = (accept: boolean) => (e: MouseEvent) => e.detail > 1 || answer(accept)
  return (
    <div className="flex flex-wrap items-center gap-2">
      <Button size="sm" disabled={busy || off} onClick={press(true)}>{t('rules.accept')}</Button>
      <Button size="sm" variant="outline" disabled={busy || off} onClick={press(false)}>{t('rules.decline')}</Button>
      <Button size="sm" variant="ghost" disabled={busy} onClick={onEdit}>{t('rules.edit')}</Button>
      {children}
    </div>
  )
}

/** Whether the suggestion drawn is the one that waits, against the text it is drawn against. */
const stands = (drawn: Rules, now: Rules) => drawn.suggestion !== null && drawn.suggestion.id === now.suggestion?.id && drawn.version === now.version

function Text({ project, now, most, writing, wrote, who, onMessage }: Around & { now: Rules; most: number; writing: Writing; wrote: (r: ProjectRules) => void }) {
  const { t, when } = useProjectsText()
  const { audience } = now
  const written = writing.draft
  const text = written?.text ?? now.text
  const [drawn, setDrawn] = useState(now)
  // The text in force that the user's own is shown against, once a save of it was refused. A save
  // takes its place while it is shown, and no longer: the draft keeps the version it was started from.
  const [beside, setBeside] = useState<Rules | null>(null)
  if (beside && !written) setBeside(null)
  // The version of the text that is drawn, and the one that a save takes the place of.
  const on = written?.on ?? now.version
  const over = beside?.version ?? on
  const [keeps, setKeeps] = useState(false)
  const answering = useAct()
  const busy = answering.busy || writing.busy
  const field = useRef<HTMLTextAreaElement>(null)
  const head = useRef<HTMLParagraphElement>(null)
  const asked = useRef(false)
  useEffect(() => {
    // Opened by a press, whose button is gone: the keyboard goes to the beginning of what is to be read.
    if (asked.current) head.current?.focus()
    asked.current = false
  }, [drawn])

  const mine = (r: ProjectRules) => r.items.find(i => i.audience === audience)!
  /** After a write of this window: the suggestion it ended is gone, and one that came meanwhile waits to be asked for. */
  const settle = (r: Receipt<ProjectRules>) => {
    // Written and not read back: the page's next read has it.
    const after = notRead(r) ? null : mine(r)
    if (!notRead(r)) wrote(r)
    setDrawn(d => (after && stands(d, after) ? d : { ...(after ?? now), suggestion: null }))
  }
  const show = () => {
    asked.current = now.suggestion !== null
    answering.clear()
    setDrawn(now)
  }
  const answer = async (accept: boolean) => {
    const done = await answering.run(() => calls.answerRules(drawn.suggestion!.id, accept))
    if (done) settle(done.value)
  }
  const edit = () => {
    setKeeps(written !== null)
    if (!written) writing.write({ on: drawn.version, text: drawn.suggestion!.text })
    field.current?.focus()
  }
  const save = async () => {
    const done = await writing.save(project, audience, over)
    if (!done) return
    setBeside(null)
    settle(done)
  }
  const compare = async () => {
    const done = await writing.run(() => calls.rules(project))
    if (!done) return
    wrote(done.value)
    setBeside(mine(done.value))
  }

  // The service stores and measures a text without the white space at its end.
  const left = most - new TextEncoder().encode(JSON.stringify(text.trimEnd())).length
  const version = { no: now.version, when: now.since === null ? '' : when(Date.parse(now.since)) }
  return (
    <div className="flex flex-col gap-3 pr-1 pb-1">
      <p className="text-ink-2">{t(`rules.reads.${audience}`)}</p>
      {drawn.suggestion && (
        <section className="flex flex-col gap-2 rounded-sm border border-line p-3" aria-label={t('rules.suggested')}>
          <p ref={head} tabIndex={-1} className="flex flex-wrap items-baseline gap-x-2 outline-none">
            {t('rules.suggests', { who: visible(who(drawn.suggestion.agent) ?? t('rules.theManager')) })}
            <button type="button" className="text-xs text-you-ink underline underline-offset-2" onClick={() => onMessage(drawn.suggestion!.message)}>
              {t('rules.message')}
            </button>
          </p>
          <Changes from={drawn.text} to={drawn.suggestion.text} />
          <SuggestionButtons answer={answer} off={!stands(drawn, now)} busy={busy} onEdit={edit}>
            {!stands(drawn, now) && (
              <span role="status" className="ml-auto flex items-center gap-2 text-xs">
                {t('rules.stale')}
                <Button size="xs" variant="outline" disabled={busy} onClick={show}>{t(now.suggestion ? 'rules.present' : 'rules.putAway')}</Button>
              </span>
            )}
          </SuggestionButtons>
          {keeps && written && <p role="status" className="text-xs text-ink-2">{t('rules.editHeld')}</p>}
          {answering.error !== null && stands(drawn, now) && <RefusalLine error={answering.error} />}
        </section>
      )}
      <div className="flex min-h-6 flex-wrap items-center gap-2 text-xs text-ink-2">
        {now.version === 0 ? t('rules.never') : t(now.text === '' ? 'rules.emptied' : 'rules.since', version)}
        {!drawn.suggestion && now.suggestion && (
          <span role="status" className="ml-auto flex items-center gap-2 text-ink">
            {t('rules.arrived')}
            <Button size="xs" variant="outline" onClick={show}>{t('rules.show')}</Button>
          </span>
        )}
      </div>
      <DraftTextarea
        ref={field}
        aria-label={t(`rules.names.${audience}`)}
        value={text}
        onChange={e => writing.keep({ on, text: e.target.value }, over, now)}
        className="h-[min(30vh,260px)] resize-y rounded-sm border border-input bg-transparent px-2.5 py-1.5 font-mono text-xs leading-5 outline-none focus-visible:border-ring"
      />
      <p className="text-xs text-ink-2">{t('rules.open')}</p>
      {writing.error !== null && <RefusalLine error={writing.error} />}
      {beside && (
        <div className="flex flex-col gap-2">
          <p>{t('rules.compared', { no: beside.version })}</p>
          <Changes from={beside.text} to={text} />
        </div>
      )}
      <div className="flex flex-wrap items-center gap-2">
        <Button size="sm" disabled={busy || !written} onClick={() => void save()}>{t('form.save')}</Button>
        {written && <Button size="sm" variant="ghost" disabled={busy} onClick={() => writing.write(null)}>{t('rules.discard')}</Button>}
        {older(writing.error) && <Button size="sm" variant="outline" disabled={busy} onClick={() => void compare()}>{t('rules.compare')}</Button>}
        {left < most / 10 && (
          <span className={left < 0 ? 'ml-auto text-xs text-hold-ink' : 'ml-auto text-xs text-ink-2'}>
            {left < 0 ? t('rules.over', { percent: Math.ceil((-left * 100) / most) }) : t('rules.room', { percent: Math.floor((left * 100) / most) })}
          </span>
        )}
      </div>
    </div>
  )
}
