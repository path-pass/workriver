// The picked task in full: what went in, what came out and its checks (page.md 5.1a). Copied
// from the present page's work/TaskDetail.tsx and cut to what the new record holds.
import { useContext, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { visible } from '@/content/visible'
import { Button } from '@/ui/primitives/button'
import { untested, finderLabel, findingsOf } from './select'
import type { Task, Trace, Unit } from './types'
import { contentLang } from '@/i18n'
import { cn } from '@/lib/utils'
import { Who } from '@/agents/Mark'
import { Slot, SLOT } from '@/content/Chips'
import { CopyButton } from '@/ui/CopyButton'
import { Icon } from '@/ui/Icon'
import { Tip } from '@/ui/Tip'
import * as calls from '../../api/calls'
import { Broken, Refused, Unreachable } from '../../api/client'
import { Partly, useLive } from '../../api/useLive'
import { FailedRead } from '../../app/frames'
import { Files } from '../../attachments/Files'
import { Chip, NotHere, Refs, RefsContext } from '../../chat/refs'
import { FindingNotes, Findings, useFindings } from './Findings'
import { GateOutput } from './GateForm'
import { Prose } from './Prose'
import { Add, DropTask } from './Add'
import { DecisionsContext } from './decisions'
import { useKept } from '../../lib/kept'
import { kindIcon } from '../kinds'
import { useIntentText } from '../text'

const glyph = (n: Task) => kindIcon(n.its, n.state === 'running' ? 'doing' : n.state === 'waiting' ? 'you' : n.state)

/** The checks run on a piece of work, one line each; with none, done work says so quietly. */
function Checks({ n }: { n: Task }) {
  const { t } = useIntentText()
  const list = n.output.evidence
  if (!list.length) return untested(n) ? <div className="mt-2 flex items-center gap-1.5 text-xs text-ink-2"><Icon name="untested" className="size-3.5" />{t('evidence.none')}</div> : null
  return (
    <ul className="mt-2 flex flex-col gap-1" aria-label={t('evidence.label')}>
      {list.map((e, k) => (
        <li key={k} className="check" data-result={e.result}>
          {e.result && <><Icon name={e.result === 'passed' ? 'check' : 'no'} className="size-3.5" /><span className="sr-only">{t(`evidence.${e.result}`)}</span></>}
          <code className="min-w-0 truncate" title={visible(e.command)}>{visible(e.command)}</code>
          <CopyButton text={e.command} />
          <span className="flex-none text-ink-2" lang={contentLang(e.summary)}>{visible(e.summary)}</span>
          <Files list={e.files ?? []} />
        </li>
      ))}
    </ul>
  )
}

/**
 * Who did the work: the harness and the model its agent said. The session and where the
 * harness keeps it are recorded, not shown.
 */
export function Traced({ trace }: { trace: Trace }) {
  const { t } = useIntentText()
  return (
    <div className="border-b border-line px-3 py-1.5 text-xs text-ink-2 wrap-anywhere" aria-label={t('task.trace')}>
      {visible([trace.harness ?? t('task.noHarness'), trace.model ?? t('task.noModel'), trace.asked && t('task.asked', { model: trace.asked })].filter(Boolean).join(' · '))}
    </div>
  )
}

/**
 * What was added to what a task asks after it was recorded: under what
 * it asked first, never merged into it; each with its author's mark and time, oldest first.
 * Where the output is under the input (a narrow panel), one that comes while it is open waits
 * behind "1 new addition", in a place that was there: nothing under it moves. `came`: those, and
 * those of the findings that caused the task, whose list is under this one. `always`: at any
 * width, for several causes, an addition to one being above the next.
 */
export function Added({ n, came, always = false, again }: { n: Task; came: string[]; always?: boolean; again: () => void }) {
  const { t, when } = useIntentText()
  const list = n.input.notes
  const held = (id: string) => came.includes(id) && (always ? 'hidden' : 'hidden @min-[560px]/task:block')
  return (
    <>
      {list.length > 0 && (
        <ul className={cn('mt-2 flex flex-col gap-2 border-l-2 border-line pl-2.5', list.every(x => came.includes(x.id)) && (always ? 'hidden' : 'hidden @min-[560px]/task:flex'))} aria-label={t('task.addedList')}>
          {list.map(x => (
            <li key={x.id} className={cn(held(x.id))} data-held={came.includes(x.id) || undefined}>
              <div className="flex items-center gap-1.5 text-xs text-ink-2">
                {x.you ? <Icon name="you" className="size-3.5" /> : <Who name={x.by} />}
                {x.you ? t('task.addedByYou') : t('task.added', { by: visible(x.by) })} · {when(Date.parse(x.at))}
              </div>
              {x.text && <div className="mt-0.5"><Prose text={x.text} /></div>}
              <Files list={x.files ?? []} />
            </li>
          ))}
        </ul>
      )}
      <div className={cn('h-5 text-xs', !always && '@min-[560px]/task:hidden')} data-came-place="">
        {came.length > 0 && <button type="button" className="underline underline-offset-2" onClick={again} data-came="">{t('task.came', { count: came.length })}</button>}
      </div>
    </>
  )
}

/**
 * How a delivered design stands. Its first two lines are there from the delivery on: an answer, a
 * correction or a first revision that comes moves nothing under them. What is said and the ids have
 * their room first; a title takes what is left.
 */
function Stands({ gate, confirmed, amended, replacedBy, atWork }: NonNullable<Task['standing']>) {
  const { t } = useIntentText()
  const names = useContext(RefsContext)?.names
  const line = (said: string, id?: string, before?: string) => {
    const name = id === undefined ? undefined : names?.[id]
    return (
      <div className="flex h-5 items-center gap-1 whitespace-nowrap">
        {before && <span className="flex-none">{before}</span>}
        <span className="flex-none">{said}</span>
        {id !== undefined && (name ? <Chip id={id} n={name} short /> : <NotHere id={id} />)}
      </div>
    )
  }
  const [first, second] = [replacedBy && ([t('standing.revised'), replacedBy] as const), atWork && ([t('standing.revising'), atWork] as const)].filter(x => x !== undefined && x !== '')
  const since = amended ? t('gate.amendedSince') : ''
  return (
    <div className="min-h-10 text-xs text-ink-2" data-standing={confirmed === undefined ? 'open' : confirmed ? 'confirmed' : 'refused'}>
      {line(t(gate === undefined ? 'standing.notAsked' : confirmed === undefined ? 'standing.open' : confirmed ? 'standing.confirmed' : 'standing.refused'), gate)}
      {first ? line(first[0], first[1], since && `${since} ·`) : line(since)}
      {second && line(...second)}
    </div>
  )
}

/** The delivery note, whole: a long one's message is read (its beginning until then, and when that fails). */
function Delivered({ note, whole }: { note: string; whole?: string }) {
  return <WholeNote note={note} read={useWhole(whole)} />
}

const useWhole = (whole?: string) => useLive(whole === undefined ? null : `delivery:${whole}`, [], () => calls.message(whole!))

function WholeNote({ note, read, quiet = false }: { note: string; read: ReturnType<typeof useWhole>; quiet?: boolean }) {
  const lookup = useContext(RefsContext)!
  return (
    <RefsContext.Provider value={read.data?.names ? { ...lookup, names: { ...lookup.names, ...read.data.names } } : lookup}>
      <Prose text={read.data?.message.text ?? note} fold={false} />
      {!quiet && read.error !== undefined && <FailedRead error={read.error} retry={read.retry} />}
    </RefsContext.Provider>
  )
}

/**
 * The long texts a gate asks about, by their messages, as they are on the page now: one read. A
 * refused text is not whole here any more, whatever became of the others; one with no answer
 * keeps what it had, and is read again.
 */
function useAsked(messages: string[]): Map<string, ReturnType<typeof useWhole>> {
  type One = Pick<ReturnType<typeof useWhole>, 'data' | 'error'>
  const had = useRef(new Map<string, One>())
  const { data, retry } = useLive(messages.length ? `asked:${messages.join(',')}` : null, [], async () => {
    let lost = false
    const got = await Promise.all(messages.map(m => calls.message(m).then((data): One => ({ data, error: undefined }), (error): One => {
      if (error instanceof Refused || error instanceof Broken) return { data: undefined, error }
      if (!(error instanceof Unreachable)) throw error
      lost = true
      return had.current.get(m) ?? { data: undefined, error }
    })))
    had.current = new Map(messages.map((m, k) => [m, got[k]!]))
    if (lost) throw new Partly(had.current)
    return had.current
  })
  return new Map(messages.map(m => [m, { data: undefined, error: undefined, ...data?.get(m), retry }]))
}

/**
 * A long text the user is asked about: in a place of one height that scrolls, so that nothing
 * under it moves when the rest comes. Until it is whole here a line at the foot of that place says
 * so, or that it could not be read, with a way to try again; until then no yes to it can be sent.
 */
function AskedWhole({ note, read }: { note: string; read: ReturnType<typeof useWhole> }) {
  const { t } = useIntentText()
  const here = read.data !== undefined
  return (
    <div className="h-60 overflow-y-auto rounded-sm border border-line px-2" tabIndex={0} role="group" aria-label={t('gate.asks')} data-asked-whole={here ? 'here' : read.error !== undefined ? 'failed' : 'reading'}>
      <WholeNote note={note} read={read} quiet />
      {!here && (
        <div className="sticky bottom-0 border-t border-line bg-surface">
          {read.error !== undefined ? <FailedRead error={read.error} retry={read.retry} /> : <p className="py-1.5 text-xs text-ink-2" role="status">{t('gate.reading')}</p>}
        </div>
      )}
    </div>
  )
}

/**
 * The height its facts had when the task was opened (`on`), as the basis of their box: the model
 * recorded at the end may wrap otherwise than the one that ran, and what is under them stays
 * where it is; a longer one is scrolled to. Measured anew for another width, and once `read`.
 */
function useKeptHeight(on: boolean, read: boolean) {
  const facts = useRef<HTMLDivElement>(null)
  const box = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    const f = facts.current, b = box.current
    if (!on || !f || !b) return
    let width = -1
    const measure = () => {
      if (b.offsetWidth === width) return
      width = b.offsetWidth
      f.style.flexBasis = `${b.offsetHeight}px`
    }
    measure()
    const watch = new ResizeObserver(measure)
    watch.observe(b)
    return () => watch.disconnect()
  }, [on, read])
  return { facts, box }
}

/** Who made it, and when it was made, started and first delivered. */
function Times({ by, you, made, started, delivered }: NonNullable<Task['times']>) {
  const { t, when } = useIntentText()
  const at = (s: string) => when(Date.parse(s))
  return (
    <div className="px-3 pb-1.5 text-xs wrap-anywhere text-ink-2" data-times="">
      {[(you || by !== undefined) && t('task.made', { by: you ? t('task.you') : visible(by!), when: at(made) }), started && t('task.started', { when: at(started) }), delivered && t('task.delivered', { when: at(delivered) })].filter(Boolean).join(' · ')}
    </div>
  )
}

/** Who said it is no longer needed, when, and why. `line`: in one line, cut, with nothing to press. */
function Dropped({ by, you, at, why, line = false }: NonNullable<Task['dropped']> & { line?: boolean }) {
  const { t, when } = useIntentText()
  const who = t(you ? 'task.droppedByYou' : 'task.droppedBy', { by: visible(by), when: when(Date.parse(at)) })
  if (line) return <span className="flex min-w-0 items-center gap-1.5 text-xs text-ink-2" title={visible(why)} data-dropped=""><Icon name="dropped" className="size-3.5" /><span className="min-w-0 truncate">{who} · <span lang={contentLang(why)}>{visible(why)}</span></span></span>
  return (
    <div className="flex flex-col gap-1 text-sm" data-dropped="">
      <span className="flex items-center gap-1.5 text-xs text-ink-2"><Icon name="dropped" className="size-3.5" />{who}</span>
      <span className="whitespace-pre-line wrap-anywhere" lang={contentLang(why)}><Refs text={why} /></span>
    </div>
  )
}

/** The head's words; a long agent's name gives way to the others, and is whole on hover and on focus. */
function Title({ kind, agent, state }: { kind: string; agent: string | null; state: string }) {
  if (agent === null) return <span className="min-w-0 flex-1 truncate">{kind} · {state}</span>
  return (
    <Tip text={agent}>
      <span tabIndex={0} className="flex min-w-0 flex-1 overflow-hidden whitespace-pre" data-who-what="">
        <span className="flex-none">{kind} · </span>
        <span className="min-w-[1.5em] truncate">{visible(agent)}</span>
        <span className="flex-none"> · {state}</span>
      </span>
    </Tip>
  )
}

/**
 * `finding`: the one of its findings the address names. `link`: its address. `waits`: what its agent waits on, or since when it is idle. `narrow`: it
 * is in the graph's place, and closing it goes back there.
 */
export function Detail({ unit, n, finding, onPick, link = '', waits, onClose, narrow = false }: { unit: Unit; n: Task; finding?: string; onPick: (task: string, finding?: string) => void; link?: string; waits?: ReactNode; onClose?: () => void; narrow?: boolean }) {
  const { t, when } = useIntentText()
  // Work not done when it was opened keeps the lines that may come and go, whatever becomes of it: nothing under them moves.
  const [open] = useState(n.kind !== 'gate' && (n.state === 'todo' || n.state === 'running'))
  const { facts, box } = useKeptHeight(open, unit.read)
  const byId = (id?: string) => unit.tasks.find(x => x.id === id)
  const chip = (id: string) => {
    const x = byId(id)
    return x ? <Chip key={id} id={id} n={{ kind: 'task', name: x.name, title: x.title, project: unit.project, intent: unit.id, earlier: false }} /> : unit.read && <NotHere key={id} id={id} />
  }
  const quiet = (text: string) => <div className="text-xs text-ink-2">{text}</div>
  const causes = n.input.causes.flatMap(c => {
    const by = byId(c.review)
    return by ? findingsOf(by).filter(f => c.findings.includes(f.id)).map(f => ({ by, f })) : []
  })
  const over = n.state === 'done' || n.state === 'dropped'
  // Its foot stays when the task ends while it is open: a drop made then is said there, in one line of text, and moves nothing.
  // One opened late has it for what was written and not sent.
  const { late } = unit
  const drafts = useContext(DecisionsContext)
  const [had] = useState(!over)
  const [foot] = useState(!late.add || !late.drop || !!drafts?.adds.has(n.id) || !!drafts?.notes.has(n.id))
  const { came, again, own } = useKept([...n.input.notes, ...causes.flatMap(c => c.f.notes ?? [])], x => x.id)
  const several = causes.length > 1
  const found = useFindings(n, finding)
  const asked = useAsked(n.input.asks?.flatMap(e => e.whole ?? []) ?? [])
  const caused = causes.length > 0 && (
    <div className="mt-2" data-cause="">
      <h4 className="text-xs text-ink-2">{t('finding.causes')}</h4>
      {causes.map(({ by, f }) => (
        // The way to its review beside its text, not around it: the text has links of its own.
        <div key={by.id + f.id} data-cause-of={f.id}>
        <div className="cause">
          <button type="button" className="flex flex-none items-baseline gap-1.5" onClick={() => onPick(by.id, f.id)}>
            <Icon name={glyph(by)} />
            <span className="flex-none">{finderLabel(t, by)}</span>
            <span className="flex-none font-mono text-xs font-semibold">{visible(f.name)}</span>
          </button>
          <div className="min-w-0"><Prose text={f.problem} fold={false} /></div>
        </div>
        <Files list={f.files ?? []} />
        <FindingNotes f={f} came={came} always={several} />
        </div>
      ))}
    </div>
  )
  // The delivery's, under its note.
  const files = <Files list={found.above.files ?? []} />
  let head: ReactNode, input: ReactNode, output: ReactNode
  if (n.kind === 'review') {
    const of = n.input.of
    head = <><Icon name={glyph(n)} /><Title kind={finderLabel(t, n)} agent={n.agent} state={t(`state.${n.state}`)} /></>
    input = <>{of && <div className="mb-1"><Slot text={t('io.changesOf', { label: SLOT })}>{chip(of)}</Slot>{n.input.sha && <span className="font-mono text-xs text-ink-2"> · {visible(n.input.sha.slice(0, 8))}</span>}</div>}<Prose text={n.input.text || n.title} /><Added n={n} came={came} always={several} again={again} />{caused}</>
    const note = found.above.note && <div className="mt-2"><Delivered note={found.above.note} whole={found.above.whole} />{files}</div>
    // Tests report first; what they found is after it.
    const tests = n.its.kind === 'tests'
    output = <>
      {tests && note}
      <Findings unit={unit} n={n} shown={found} finding={finding} lead={unit.lead} onPick={onPick}
        none={n.state !== 'dropped' && quiet(t(n.state === 'todo' ? 'io.notStarted' : n.state === 'running' ? 'io.noFindingsYet' : 'io.noFindings'))} />
      {!tests && note}
      <Checks n={n} />
    </>
  } else if (n.kind === 'gate') {
    head = <><Icon name={glyph(n)} /><Title kind={finderLabel(t, n)} agent={null} state={t(`state.${n.state}`)} /></>
    input = <>
      {/* It never comes to wait then: this is why. One that waits already can still be answered. */}
      {n.input.predecessorDropped && (n.state === 'todo' || n.state === 'waiting') && <p className="mb-1 text-xs text-hold-ink">{t(n.state === 'waiting' ? 'task.predecessorDroppedWaits' : 'task.predecessorDropped')}</p>}
      <Prose text={n.input.text || n.title} />
      <Added n={n} came={came} always={several} again={again} />
      {n.input.asks && (
        <div className="mt-2" data-asks="">
          <h4 className="text-xs text-ink-2">{t(n.input.asks.length ? 'gate.asks' : 'gate.asksNone')}</h4>
          {n.input.asks.map(e => (
            <div key={e.task} className="mt-1 flex flex-col gap-1">
              {/* What shows is the text it began to wait with, which the answer is about. The mark has its room before it comes: no button under it moves. */}
              <div className="flex flex-wrap items-baseline gap-x-1.5">{byId(e.task) ? chip(e.task) : visible(e.title)}<span className={cn('text-xs text-ink-2', !e.amended && 'invisible')} data-amended={e.amended || undefined}>{t('gate.amendedSince')}</span></div>
              {e.whole !== undefined ? <AskedWhole key={e.whole} note={e.note ?? ''} read={asked.get(e.whole)!} /> : e.note && <Prose text={e.note} fold={false} />}
            </div>
          ))}
        </div>
      )}
      {caused}
    </>
    output = <><GateOutput unit={unit} gate={n} unread={[...asked.values()].some(r => r.data === undefined)} /><Checks n={n} /></>
  } else {
    head = <>{n.agent ? <Who name={n.agent} /> : <Icon name={glyph(n)} />}<Title kind={finderLabel(t, n)} agent={n.agent} state={t(`state.${n.state}`)} /></>
    input = <>
      <Prose text={n.input.text || n.title} />
      <Added n={n} came={came} always={several} again={again} />
      {caused}
    </>
    output = <>
      {n.state === 'todo' ? quiet(t('io.notStarted')) : n.state === 'running' && quiet(t('io.notDelivered'))}
      {n.standing && <Stands {...n.standing} />}
      {n.output.note && <div className="mt-1"><Delivered note={n.output.note} whole={n.output.whole} />{files}</div>}
      <Checks n={n} />
    </>
  }
  // Violet marks where the user is to act (page.md 2).
  const yours = (n.kind === 'gate' && n.state === 'waiting') || undefined
  return (
    <div className="@container/task mx-2 mt-1 mb-2 flex min-h-0 flex-1 flex-col overflow-x-hidden overflow-y-auto rounded-md border border-line bg-surface data-you:border-you" data-you={yours} data-task-panel={n.id} data-kind={n.kind}>
      <div className="flex flex-none items-center gap-1.5 px-3 py-2 text-sm font-semibold [--who-ground:transparent] data-you:bg-you-bg data-you:text-you-ink" data-panel-head="" data-you={yours}>
        {head}
        {/* Blind: its findings were made without seeing other work; weigh agreement accordingly. */}
        {n.blind && <Tip text={t('task.blindHint')}><span className="flex flex-none items-center gap-1 font-normal whitespace-nowrap"><Icon name="blind" className="size-3.5" />{t('task.blind')}</span></Tip>}
        <span className="ml-auto flex flex-none items-center gap-1">
          {/* Its own link: to send someone straight here. */}
          <CopyButton text={link} aria={t('link.copy')} className="hover:bg-surface/60" />
          {onClose && (narrow ? <Button variant="ghost" size="xs" onClick={onClose} data-close="">{t('task.back')}</Button> : <Button variant="ghost" size="icon-xs" aria-label={t('task.close')} onClick={onClose} data-close=""><Icon name="no" className="size-3.5" /></Button>)}
        </span>
      </div>
      {/* When the panel is low what scrolls gives way: its facts first, then a drop's words and the texts, to
          their least; the user's part last. Lower than all of those together, the panel itself scrolls. */}
      <div className={cn('min-h-6 shrink-[1000000] overflow-y-auto', !open && 'border-b border-line')} data-facts="" ref={facts}>
        <div ref={box}>
        {n.trace ? <Traced trace={n.trace} /> : open && <div className="border-b border-line px-3 py-1.5 text-xs text-ink-2">{t('task.notAssigned')}</div>}
        <div className="flex flex-wrap items-baseline gap-x-1.5 gap-y-1 px-3 py-1.5 text-xs text-ink-2">
          <span className="font-mono text-ink">{visible(n.name)}</span>
          <span className="text-ink" lang={contentLang(n.title)}>{visible(n.title)}</span>
          {n.branch !== undefined && <span className="font-mono wrap-anywhere">· {visible(n.branch)}</span>}
          {n.after.length > 0 && <span className="flex flex-wrap items-baseline gap-1">· {t('task.after')} {n.after.map(chip)}</span>}
        </div>
        {n.times && <Times {...n.times} />}
        </div>
      </div>
      {open && <div className="flex h-6 flex-none items-start border-b border-line px-3 text-xs whitespace-nowrap" data-waits="">{waits}</div>}
      {n.dropped && !(had && foot) && <div className="max-h-24 min-h-9 shrink-[1000] overflow-y-auto border-b border-line px-3 py-2" tabIndex={0} role="group" aria-label={t('task.dropping')}><Dropped {...n.dropped} /></div>}
      <div className="min-h-8 flex-[1_1000_96px] overflow-y-auto" tabIndex={0} role="group" aria-label={visible(n.name)}>
      <div className={cn('grid text-sm wrap-anywhere', n.kind === 'review' ? '@min-[560px]/task:grid-cols-[1fr_2fr]' : '@min-[560px]/task:grid-cols-2')}>
        <div className="min-w-0 p-3" data-io="input"><h3 className="mb-1.5 flex items-baseline gap-2 text-xs font-semibold whitespace-nowrap text-ink-2">{t('io.input')}{n.input.readEarlier && <span className="min-w-0 truncate font-normal">{t('io.readEarlier')}</span>}</h3>{input}</div>
        <div className="min-w-0 border-t border-line p-3 @min-[560px]/task:border-t-0 @min-[560px]/task:border-l" data-io="output">
          <h3 className="mb-1.5 flex items-baseline gap-2 text-xs font-semibold whitespace-nowrap text-ink-2">
            {t('io.output')}
            {n.amended && <span className="min-w-0 truncate font-normal">{t('io.amended', { when: when(Date.parse(n.amended)) })}</span>}
            {/* In a line that is there whatever comes: what it says moves nothing. */}
            {found.came}
          </h3>
          {output}
        </div>
      </div>
      </div>
      {foot && (
        <div className="group/foot flex max-h-1/2 min-h-9 shrink flex-wrap items-center gap-2 overflow-y-auto border-t border-line px-2 py-1" data-foot="">
          <Add on="task" id={n.id} late={late.add} onAdded={id => own(id, 'comes')} />
          <DropTask task={n.id} intent={unit.id} late={late.drop} said={n.dropped && had && <Dropped {...n.dropped} line />} />
        </div>
      )}
    </div>
  )
}
