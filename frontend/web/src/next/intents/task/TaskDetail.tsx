// The picked task: what went in, what came out and its checks (page.md 5.1a), carried from the
// present page's panel: the same order, words and marks, on what the new record holds.
import { useContext, type ReactNode } from 'react'
import { Who } from '@/agents/Mark'
import { visible } from '@/content/visible'
import { Folded } from '@/content/Prose'
import { contentLang } from '@/i18n'
import { cn } from '@/lib/utils'
import { Button } from '@/ui/primitives/button'
import { CopyButton } from '@/ui/CopyButton'
import { Icon } from '@/ui/Icon'
import { Tip } from '@/ui/Tip'
import { Slot, SLOT } from '@/content/Chips'
import * as calls from '../../api/calls'
import { useLive } from '../../api/useLive'
import type { TaskRow } from '../../api/wire'
import { FailedRead } from '../../app/frames'
import { MarkdownView } from '../../app/MarkdownView'
import { CHAT_MARKDOWN, Chip, NotHere, RefsContext } from '../../chat/refs'
import { useKept } from '../../lib/kept'
import { useIntentText } from '../text'
import type { Task, Trace } from './types'

/** Finished work handed in with no check run. */
const untested = (n: Task) => n.kind === 'implement' && !n.research && n.state === 'done' && n.output.evidence.length === 0

/** A text of the record, its ids as chips. */
const Text = ({ text }: { text: string }) => <MarkdownView text={text} compact extend={CHAT_MARKDOWN} webLinks />

/** The checks run on a piece of work, one line each; with none, done work says so quietly. */
function Checks({ n }: { n: Task }) {
  const { t } = useIntentText()
  const list = n.output.evidence
  if (!list.length) return untested(n) ? <div className="mt-2 flex items-center gap-1.5 text-xs text-ink-2"><Icon name="untested" className="size-3.5" />{t('task.untested')}</div> : null
  return (
    <ul className="mt-2 flex flex-col gap-1" aria-label={t('task.evidence')}>
      {list.map(e => (
        <li key={e.id} className="check flex-wrap wrap-anywhere">
          <code className="min-w-0">{visible(e.command)}</code>
          <CopyButton text={e.command} />
          <span className="min-w-0 text-ink-2" lang={contentLang(e.summary)}>{visible(e.summary)}</span>
        </li>
      ))}
    </ul>
  )
}

/**
 * Who did the work: the harness and the model its agent said, and since when it is idle on it.
 * Its line is there before an agent is: one that comes moves nothing.
 */
export function Traced({ trace, idle }: { trace?: Trace; idle?: string }) {
  const { t } = useIntentText()
  const said = trace && [trace.harness ?? t('task.noHarness'), trace.model ?? t('task.noModel'), trace.asked && t('task.asked', { model: trace.asked }), idle && t('task.idle', { since: idle })]
  return (
    <div className="h-4 truncate text-xs text-ink-2" aria-label={t('task.trace')}>
      {said && visible(said.filter(Boolean).join(' · '))}
    </div>
  )
}

/**
 * What was added to what a task asks after it was recorded: under what it asked first, never
 * merged into it; each with its author's mark and time, oldest first. Where the output is under
 * the input (a narrow panel), one that comes while it is open waits behind "1 new addition",
 * whose place is there from the start: it moves nothing the reader may be about to press.
 */
export function Added({ n }: { n: Task }) {
  const { t, when } = useIntentText()
  const { came, again } = useKept(n.input.notes, x => x.id)
  return (
    <>
      {n.input.notes.length > 0 && (
        <ul className="mt-2 flex flex-col gap-2 border-l-2 border-line pl-2.5" aria-label={t('task.addedList')}>
          {n.input.notes.map(x => (
            <li key={x.id} className={cn(came.includes(x.id) && 'hidden @min-[560px]/task:block')} data-held={came.includes(x.id) || undefined}>
              <div className="flex items-center gap-1.5 text-xs text-ink-2">
                <Who name={x.by} />
                {t('task.added', { by: visible(x.by) })} · {when(Date.parse(x.at))}
              </div>
              <div className="mt-0.5"><Text text={x.text} /></div>
            </li>
          ))}
        </ul>
      )}
      <div className="h-5 text-xs @min-[560px]/task:hidden" data-came-place="">
        {came.length > 0 && <button type="button" className="underline underline-offset-2" onClick={again} data-came="">{t('task.came', { count: came.length })}</button>}
      </div>
    </>
  )
}

/** The finding that caused it; a click opens its review. */
function Caused({ n, onPick }: { n: Task; onPick: (task: string) => void }) {
  const { t } = useIntentText()
  const c = n.input.cause
  if (!c) return null
  return (
    <div className="mt-2" data-cause="">
      <h4 className="text-xs text-ink-2">{t('task.causes')}</h4>
      <button type="button" className="cause" onClick={() => onPick(c.review)}>
        <Icon name="code-review" />
        <span className="flex-none">{t('task.kind.review')}</span>
        <span className="flex-none font-mono text-xs font-semibold">{c.severity}</span>
        <span className="flex-none text-xs text-ink-2">{t('task.finding', { no: c.no })}</span>
        <span className="min-w-0 whitespace-pre-line" lang={contentLang(c.problem)}>{visible(c.problem)}</span>
      </button>
    </div>
  )
}

/** The delivery note, whole: a long one's message is read (its beginning until then, and when that fails). */
function Delivered({ note, whole }: { note: string; whole?: string }) {
  const read = useLive(whole === undefined ? null : `delivery:${whole}`, [], () => calls.message(whole!))
  const lookup = useContext(RefsContext)!
  return (
    <RefsContext.Provider value={read.data?.names ? { ...lookup, names: { ...lookup.names, ...read.data.names } } : lookup}>
      <Text text={read.data?.message.text ?? note} />
      {read.error !== undefined && <FailedRead error={read.error} retry={read.retry} />}
    </RefsContext.Provider>
  )
}

const glyph = (n: Task) =>
  n.kind === 'review' ? 'code-review'
  : n.kind === 'gate' ? 'gate-test'
  : n.research && (n.state === 'done' || n.state === 'todo') ? 'research'
  : ({ done: 'check', running: 'pen', todo: 'ring', waiting: 'ring', dropped: 'ring' })[n.state]

/**
 * `rows`: the intent's tasks, for the chips of those it names. `branch`: its line's. `waits`: the
 * line of a request its agent waits on; its place is there while the work is under way.
 */
export function Detail({ n, rows, branch, idle, waits, link, onPick, onClose, narrow = false }: { n: Task; rows: TaskRow[] | undefined; branch?: string; idle?: string; waits?: ReactNode; link: string; onPick: (task: string) => void; onClose: () => void; narrow?: boolean }) {
  const { t } = useIntentText()
  const quiet = (text: string) => <div className="text-xs text-ink-2">{text}</div>
  const chip = (id: string) => {
    const r = rows?.find(x => x.id === id)
    return r ? <Chip key={id} id={id} n={{ kind: 'task', name: `${n.name.split('#')[0]}#${r.no}`, title: r.title, intent: r.intent, earlier: false }} /> : rows && <NotHere key={id} id={id} />
  }
  const input = (
    <>
      {n.input.of !== undefined && <div className="mb-1 text-xs"><Slot text={t('task.changesOf', { label: SLOT })}>{chip(n.input.of)}</Slot>{n.input.sha && <span className="font-mono text-ink-2"> · {visible(n.input.sha.slice(0, 8))}</span>}</div>}
      {n.input.predecessorDropped && <p className="mb-1 text-xs text-hold-ink">{t('task.predecessorDropped')}</p>}
      <Folded text={n.input.text || n.title}><Text text={n.input.text || n.title} /></Folded>
      <Added n={n} />
      <Caused n={n} onPick={onPick} />
    </>
  )
  // A review's findings and a gate's answer are still in their thread (page.md 3.2).
  const output = (
    <>
      {n.kind === 'review' ? quiet(t('task.inThread.review'))
        : n.kind === 'gate' ? quiet(t('task.inThread.gate'))
        : n.output.note !== undefined ? <Delivered note={n.output.note} whole={n.output.whole} />
        : n.state === 'todo' ? quiet(t('task.notStarted'))
        : n.state === 'running' && quiet(t('task.notDelivered'))}
      <Checks n={n} />
    </>
  )
  return (
    <div className="@container/task flex min-h-0 flex-1 flex-col bg-surface" data-task-panel={n.id} data-kind={n.kind}>
      <div className="flex flex-none flex-col gap-1 border-b border-line px-4 py-2 [--who-ground:transparent] data-you:bg-you-bg" data-panel-head="" data-you={(n.kind === 'gate' && n.state === 'waiting') || undefined}>
        <div className={cn('flex items-center gap-1.5 text-sm font-semibold', n.kind === 'gate' && n.state === 'waiting' && 'text-you-ink')}>
          {n.kind === 'implement' && n.agent ? <Who name={n.agent} /> : <Icon name={glyph(n)} />}
          <span className="min-w-0 truncate">{[t(`task.kind.${n.research ? 'research' : n.kind}`), n.agent && visible(n.agent), t(`task.state.${n.state}`)].filter(Boolean).join(' · ')}</span>
          {/* Blind: its findings were made without seeing other work; weigh agreement accordingly. */}
          {n.blind && <Tip text={t('task.blindHint')}><span className="flex flex-none items-center gap-1 font-normal"><Icon name="blind" className="size-3.5" />{t('task.blind')}</span></Tip>}
          <span className="ml-auto flex flex-none items-center gap-1">
            {/* Its own link: to send someone straight here. */}
            <CopyButton text={link} aria={t('task.link')} className="hover:bg-surface/60" />
            {narrow ? <Button variant="ghost" size="xs" onClick={onClose} data-close="">{t('task.back')}</Button> : <Button variant="ghost" size="icon-xs" aria-label={t('task.close')} onClick={onClose} data-close=""><Icon name="no" className="size-3.5" /></Button>}
          </span>
        </div>
        {n.kind !== 'gate' && <Traced trace={n.trace} idle={idle} />}
        <div className="flex flex-wrap items-baseline gap-x-1.5 text-xs text-ink-2">
          <span className="font-mono text-ink">{visible(n.name)}</span>
          <span className="text-ink" lang={contentLang(n.title)}>{visible(n.title)}</span>
          {branch !== undefined && <span className="font-mono wrap-anywhere">· {visible(branch)}</span>}
          {n.after.length > 0 && <span className="flex flex-wrap items-baseline gap-1">· {t('task.after')} {n.after.map(chip)}</span>}
        </div>
        {n.state === 'running' && <div className="h-5 truncate text-xs" data-waits="">{waits}</div>}
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto text-sm wrap-anywhere" tabIndex={0} role="group" aria-label={visible(n.name)}>
        <div className={cn('grid @min-[560px]/task:min-h-full', n.kind === 'review' ? '@min-[560px]/task:grid-cols-[1fr_2fr]' : '@min-[560px]/task:grid-cols-2')}>
          <section className="min-w-0 px-4 py-3" data-io="input"><h3 className="mb-1.5 text-xs font-semibold text-ink-2">{t('task.input')}</h3>{input}</section>
          <section className="min-w-0 border-t border-line px-4 py-3 @min-[560px]/task:border-t-0 @min-[560px]/task:border-l" data-io="output"><h3 className="mb-1.5 text-xs font-semibold text-ink-2">{t('task.output')}</h3>{output}</section>
        </div>
      </div>
    </div>
  )
}
