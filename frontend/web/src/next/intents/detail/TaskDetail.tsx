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
import { Files } from '../../attachments/Files'
import { Chip, NotHere, Refs } from '../../chat/refs'
import { Changed, Committed, type Made } from './Commits'
import { FindingNotes, Findings } from './Findings'
import { GateOutput } from './GateForm'
import { MergeFacts, type Merging } from './MergeFacts'
import { Given, Numbered } from './Output'
import { Prose } from './Prose'
import { Add, DropTask } from './Add'
import { DecisionsContext } from './decisions'
import { useKept } from '../../lib/kept'
import { asksForMerge, gateResult, kindIcon } from '../kinds'
import { useIntentText } from '../text'

const glyph = (n: Task) => kindIcon(n.its, n.state === 'running' ? 'doing' : n.state === 'waiting' ? 'you' : n.state)

/**
 * The checks run on a piece of work, one line each; with none, done work says so quietly. `came`: of a
 * merge gate, whose checks stand above its answer: whole, and one that comes while it is open waits with the additions,
 * the first one and `always` as there (Added).
 */
function Checks({ n, came, always = false }: { n: Task; came?: string[]; always?: boolean }) {
  const { t } = useIntentText()
  const list = n.output.evidence
  const held = always ? 'hidden' : 'hidden @min-[560px]/task:flex'
  if (!list.length) return untested(n) ? <div className="mt-2 flex items-center gap-1.5 text-xs text-ink-2"><Icon name="untested" className="size-3.5" />{t('evidence.none')}</div> : null
  return (
    <ul className={cn('mt-2 flex flex-col gap-1', list.every(e => came?.includes(e.id)) && held)} aria-label={t('evidence.label')}>
      {list.map((e, k) => (
        <li key={k} className={cn('check', came && 'items-start', came?.includes(e.id) && held)} data-result={e.result} data-held={came?.includes(e.id) || undefined}>
          {e.result && <><Icon name={e.result === 'passed' ? 'check' : 'no'} className={cn('size-3.5', came && 'mt-1')} /><span className="sr-only">{t(`evidence.${e.result}`)}</span></>}
          <div className={came ? 'min-w-0' : 'contents'}>
            <code className={came ? undefined : 'min-w-0 truncate'} title={visible(e.command)}>{visible(e.command)}</code>
            <CopyButton text={e.command} className={came && 'mx-1 align-middle'} />
            <span className="flex-none text-ink-2" lang={contentLang(e.summary)}>{visible(e.summary)}</span>
            <Files list={e.files ?? []} />
          </div>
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
              {x.text && <div className="mt-0.5"><Prose text={x.text} fold={!asksForMerge(n.its)} /></div>}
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

/** What was handed in, each: its number and title, a link to all of it, and under that a short one's text. */
function Delivered({ out: { note, long, version, files, more = [] } }: { out: Task['output'] }) {
  return [{ output: version, text: note, long, files }, ...more].map(o => (
    <div key={o.output?.id ?? ''} className="mt-2 first:mt-0" data-handed="">
      {o.output && <Numbered o={o.output} />}
      {o.text && !(o.long && o.output) && <Prose text={o.text} fold={false} />}
      <Files list={o.files ?? []} />
    </div>
  ))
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

/** The end of a panel's head: its own link, to send someone straight here, and the way out of it. */
export function HeadEnd({ link, onClose, narrow }: { link: string; onClose?: () => void; narrow: boolean }) {
  const { t } = useIntentText()
  return (
    <span className="ml-auto flex flex-none items-center gap-1">
      <CopyButton text={link} aria={t('link.copy')} className="hover:bg-surface/60" />
      {onClose && (narrow ? <Button variant="ghost" size="xs" onClick={onClose} data-close="">{t('task.back')}</Button> : <Button variant="ghost" size="icon-xs" aria-label={t('task.close')} onClick={onClose} data-close=""><Icon name="no" className="size-3.5" /></Button>)}
    </span>
  )
}

/** Input and output, side by side in a wide panel; a review's output is the wider. */
export function Sides({ input, output, review = false }: { input: ReactNode; output: ReactNode; review?: boolean }) {
  const { t } = useIntentText()
  return (
    <div className={cn('grid text-sm wrap-anywhere', review ? '@min-[560px]/task:grid-cols-[1fr_2fr]' : '@min-[560px]/task:grid-cols-2')}>
      <div className="min-w-0 p-3" data-io="input"><h3 className="mb-1.5 text-xs font-semibold text-ink-2">{t('io.input')}</h3>{input}</div>
      <div className="min-w-0 border-t border-line p-3 @min-[560px]/task:border-t-0 @min-[560px]/task:border-l" data-io="output">
        <h3 className="mb-1.5 text-xs font-semibold text-ink-2">{t('io.output')}</h3>
        {output}
      </div>
    </div>
  )
}

/** The task's input, as it was when opened: what was added to it since waits (lib/kept.ts), and so does what was added to the findings that caused it. */
function useInput(unit: Unit, n: Task, merging?: Merging) {
  const causes = n.input.causes.flatMap(c => {
    const by = unit.tasks.find(x => x.id === c.review)
    return by ? findingsOf(by).filter(f => c.findings.includes(f.id)).map(f => ({ by, f })) : []
  })
  return { causes, ...useKept([...n.input.notes, ...(merging ? n.output.evidence : []), ...causes.flatMap(c => c.f.notes ?? [])], x => x.id) }
}
type Input = ReturnType<typeof useInput>

/** The findings that caused the task, each with its review. */
function Causes({ causes, came, onPick }: Input & { onPick: (task: string, finding?: string) => void }) {
  const { t } = useIntentText()
  if (causes.length === 0) return null
  return (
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
        <FindingNotes f={f} came={came} always={causes.length > 1} />
        </div>
      ))}
    </div>
  )
}

interface GateAsks { unit: Unit; n: Task; merging?: Merging; onPick: (task: string, finding?: string) => void }

/** What a gate asks, in its panel and on its page. `always`: what comes waits at any width (Added). */
function GateInput({ unit, n, merging, onPick, input, always, whole = false }: GateAsks & { input: Input; always: boolean; whole?: boolean }) {
  const { t } = useIntentText()
  const { came, again } = input
  // A merge cannot be taken back: whoever says yes has had all of the text before them.
  const asks = <Prose text={n.input.text || n.title} fold={!whole && !asksForMerge(n.its)} />
  return (
    <>
      {/* It never comes to wait then: this is why. One that waits already can still be answered. */}
      {n.input.predecessorDropped && (n.state === 'todo' || n.state === 'waiting') && <p className="mb-1 text-xs text-hold-ink">{t(n.state === 'waiting' ? 'task.predecessorDroppedWaits' : 'task.predecessorDropped')}</p>}
      {merging && n.input.merge && n.input.sha && <MergeFacts unit={unit} {...n.input.merge} sha={n.input.sha} record={n.state === 'dropped'} {...merging} />}
      {merging ? <div className="mt-3 border-t border-line pt-2" data-of-lead=""><h4 className="text-xs text-ink-2">{t('gate.byLead')}</h4>{asks}<Checks n={n} came={came} always={always} /></div> : asks}
      <Added n={n} came={came} always={always} again={again} />
      <Given byId={id => unit.tasks.find(x => x.id === id)} list={n.input.given} title={t('gate.asks')} />
      <Causes {...input} onPick={onPick} />
    </>
  )
}

/** A gate's input and output on its page (answer/Answer.tsx), its text whole. The input's foot, "Add to what it asks", stays when the gate ends; opened late it has it for what was written and not sent. */
export function GateAsked(p: GateAsks) {
  const { unit: { late }, n } = p
  const input = useInput(p.unit, n, p.merging)
  const adds = useContext(DecisionsContext)?.adds
  const [foot] = useState(!late.add || adds?.has(n.id) === true)
  return (
    <>
      <GateInput {...p} input={input} always whole />
      {foot && <div className="min-h-6" data-foot=""><Add on="task" id={n.id} late={late.add} onAdded={id => input.own(id, 'comes')} /></div>}
    </>
  )
}

/** Its answers and the form; who dropped it and why. */
export function GateGives({ unit, n, merging }: Omit<GateAsks, 'onPick'>) {
  return <>{n.dropped && <div className="mb-2"><Dropped {...n.dropped} /></div>}<GateOutput unit={unit} gate={n} />{!merging && <Checks n={n} />}</>
}

/**
 * `made`: its commits, and those of the task it reviews. `merging`: a merge gate's line. `finding`: the one of its findings the address names. `link`: its address. `waits`: what its agent waits on, or since when it is idle. `narrow`: it
 * is in the graph's place, and closing it goes back there.
 */
export function Detail({ unit, n, made = {}, merging, finding, onPick, link = '', waits, onClose, narrow = false }: { unit: Unit; n: Task; made?: { own?: Made; reviewed?: Made }; merging?: Merging; finding?: string; onPick: (task: string, finding?: string) => void; link?: string; waits?: ReactNode; onClose?: () => void; narrow?: boolean }) {
  const { t } = useIntentText()
  // Work not done when it was opened keeps the lines that may come and go, whatever becomes of it: nothing under them moves.
  const [open] = useState(n.kind !== 'gate' && (n.state === 'todo' || n.state === 'running'))
  const { facts, box } = useKeptHeight(open, unit.read)
  const byId = (id?: string) => unit.tasks.find(x => x.id === id)
  const chip = (id: string) => {
    const x = byId(id)
    return x ? <Chip key={id} id={id} n={{ kind: 'task', name: x.name, title: x.title, project: unit.project, intent: unit.id, earlier: false }} /> : unit.read && <NotHere key={id} id={id} />
  }
  const quiet = (text: string) => <div className="text-xs text-ink-2">{text}</div>
  const over = n.state === 'done' || n.state === 'dropped'
  // Its foot stays when the task ends while it is open: a drop made then is said there, in one line of text, and moves nothing.
  // One opened late has it for what was written and not sent.
  const { late } = unit
  const drafts = useContext(DecisionsContext)
  const [had] = useState(!over)
  const [foot] = useState(!late.add || !late.drop || !!drafts?.adds.has(n.id) || !!drafts?.notes.has(n.id))
  const asked = useInput(unit, n, merging)
  const { came, again } = asked
  const several = asked.causes.length > 1
  const caused = <Causes {...asked} onPick={onPick} />
  const given = <Given byId={byId} list={n.input.given.filter(g => g.used !== 'review')} title={t('task.given')} none={n.input.given.length === 0 ? t('task.givenNone') : undefined} />
  const committed = made.own && <Committed task={n.id} made={made.own} under={!!n.output.note || n.output.evidence.length > 0 || n.kind === 'review'} awaited={n.its.kind === 'implement'} />
  let head: ReactNode, input: ReactNode, output: ReactNode
  if (n.kind === 'review') {
    const of = n.input.of
    head = <><Icon name={glyph(n)} /><Title kind={finderLabel(t, n)} agent={n.agent} state={t(`state.${n.state}`)} /></>
    input = <>{of && <div className="mb-1"><Slot text={t('io.changesOf', { label: SLOT })}>{chip(of)}</Slot>{n.input.sha && <span className="font-mono text-xs text-ink-2"> · {visible(n.input.sha.slice(0, 8))}</span>}</div>}{made.reviewed && <Changed made={made.reviewed} over={over} />}<Given byId={byId} list={n.input.given.filter(g => g.used === 'review')} title={t('io.reads')} /><Prose text={n.input.text || n.title} /><Added n={n} came={came} always={several} again={again} />{given}{caused}</>
    const note = n.output.note && <div className="mt-2"><Delivered out={n.output} /></div>
    // Tests report first; what they found is after it.
    const tests = n.its.kind === 'tests'
    output = <>
      {committed}
      {tests && note}
      {findingsOf(n).length > 0 ? <Findings unit={unit} n={n} finding={finding} lead={unit.lead} onPick={onPick} />
        : n.state !== 'dropped' && quiet(t(n.state === 'todo' ? 'io.notStarted' : n.state === 'running' ? 'io.noFindingsYet' : 'io.noFindings'))}
      {!tests && note}
      <Checks n={n} />
    </>
  } else if (n.kind === 'gate') {
    // "Done" would say of a merge gate that it is merged.
    const said = asksForMerge(n.its) && n.state === 'done' ? n.output.answers?.find(a => !a.refused) : undefined
    head = <><Icon name={glyph(n)} /><Title kind={finderLabel(t, n)} agent={null} state={said ? gateResult(t, n.its, said.result) : t(`state.${n.state}`)} /></>
    input = <GateInput unit={unit} n={n} merging={merging} onPick={onPick} input={asked} always={several} />
    output = <><GateOutput unit={unit} gate={n} />{!merging && <Checks n={n} />}</>
  } else {
    head = <>{n.agent ? <Who name={n.agent} /> : <Icon name={glyph(n)} />}<Title kind={finderLabel(t, n)} agent={n.agent} state={t(`state.${n.state}`)} /></>
    input = <>
      <Prose text={n.input.text || n.title} />
      <Added n={n} came={came} always={several} again={again} />
      {given}
      {caused}
    </>
    output = <>
      {committed}
      {n.state === 'todo' ? quiet(t('io.notStarted')) : n.state === 'running' && quiet(t('io.notDelivered'))}
      {n.output.note && <div className="mt-1"><Delivered out={n.output} /></div>}
      <Checks n={n} />
    </>
  }
  // Violet marks where the user is to act (page.md 2).
  const yours = (n.kind === 'gate' && n.state === 'waiting') || undefined
  // A merge gate that waits has a no for this; dropped, it would be as none, and the merge need not stop.
  const lateDrop = late.drop ?? (yours && asksForMerge(n.its) ? 'merge' : undefined)
  return (
    <div className="@container/task mx-2 mt-1 mb-2 flex min-h-0 flex-1 flex-col overflow-x-hidden overflow-y-auto rounded-md border border-line bg-surface data-you:border-you" data-you={yours} data-task-panel={n.id} data-kind={n.kind}>
      <div className="flex flex-none items-center gap-1.5 px-3 py-2 text-sm font-semibold [--who-ground:transparent] data-you:bg-you-bg data-you:text-you-ink" data-panel-head="" data-you={yours}>
        {head}
        {/* Blind: its findings were made without seeing other work; weigh agreement accordingly. */}
        {n.blind && <Tip text={t('task.blindHint')}><span className="flex flex-none items-center gap-1 font-normal whitespace-nowrap"><Icon name="blind" className="size-3.5" />{t('task.blind')}</span></Tip>}
        <HeadEnd link={link} onClose={onClose} narrow={narrow} />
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
      {/* What the keyboard goes to stops above the line with a gate's "Answer". */}
      <div className={cn('min-h-8 flex-[1_1000_96px] overflow-y-auto', yours && 'scroll-pb-12')} tabIndex={0} role="group" aria-label={visible(n.name)}>
      <Sides input={input} output={output} review={n.kind === 'review'} />
      </div>
      {foot && (
        <div className="group/foot flex max-h-1/2 min-h-9 shrink flex-wrap items-center gap-2 overflow-y-auto border-t border-line px-2 py-1" data-foot="">
          <Add on="task" id={n.id} late={late.add} onAdded={id => asked.own(id, 'comes')} />
          <DropTask task={n.id} intent={unit.id} late={lateDrop} said={n.dropped && had && <Dropped {...n.dropped} line />} />
        </div>
      )}
    </div>
  )
}
