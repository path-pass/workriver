// An intent's row on level two (page.md 4): its name `i14` in mono, its title on one line, its
// size after the title when it has one, and one quiet line: its state in words, and at that line's right end its machine, in its own
// place (a machine mark and its name in mono, orange while it is cut off; "no machine yet" for a draft with none). The
// picked row (the ink bar, the title in semibold) opens to two more lines: its teamlead (a
// chip that opens the agents view) and its menu "⋯" of the actions its state allows; where
// the state itself calls for one, that action is also a button on the state line.
import { useState, type ReactNode } from 'react'
import { Ellipsis, Monitor } from 'lucide-react'
import { visible } from '@/content/visible'
import { cn } from '@/lib/utils'
import { contentLang } from '@/i18n'
import { ActionItem, ActionMenu } from '@/ui/ActionMenu'
import { line as agentLine, written } from '../agents/line'
import { useAgentsText, useCause } from '../agents/text'
import { useAct } from '../api/act'
import * as calls from '../api/calls'
import type { IntentLine, Machine, Size } from '../api/wire'
import { useLive } from '../api/useLive'
import { FailedRead, RefusalLine } from '../app/frames'
import { NeedNumber } from '../app/NeedNumber'
import { PICKED, RAIL_ACT, RAIL_TONE } from '../app/roles'
import { go } from '../app/route'
import { useCutOff } from '../machines/text'
import { IntentAct } from './acts'
import { pickedIntent } from './sources'
import { useProjectsText } from './text'
import { words, type Act } from './words'

/** Moves the keyboard focus to the previous or next row of the list `from` is in. */
export function focusRow(from: HTMLElement, by: -1 | 1) {
  const list = from.closest('[data-level]')
  if (!list) return
  const all = [...list.querySelectorAll<HTMLElement>('.row-main')]
  const k = all.indexOf(from)
  all[k + by]?.focus()
}

export interface RowProps {
  /** A row of the sidebar (with its needs-you number) or of the ended list (none). */
  intent: IntentLine
  machine: Machine | undefined
  machines: Machine[]
  picked: boolean
  draggable?: boolean
  dragOver?: boolean
  onDragStart?: () => void
  onDragEnd?: () => void
  onDrop?: () => void
  /** W11 by keys: Alt+↑ / Alt+↓ on the picked row. */
  move?: (by: -1 | 1) => void
  /** What its last move came to, when it was refused or could not be made: on the row. */
  note?: ReactNode
}

export function IntentRow({ intent, machine, machines, picked, draggable = false, dragOver = false, onDragStart, onDragEnd, onDrop, move, note }: RowProps) {
  const { t, lang } = useProjectsText()
  const said = words(intent.shown, lang, useCause())
  const state = visible(t(`intent.${said.key}`, said.values))
  const name = `i${intent.no}`
  const cut = useCutOff()(machine)
  const line = (action?: ReactNode) => (
    <span className="flex w-full min-w-0 items-center gap-1.5 text-xs">
      <span className={cn('min-w-0 truncate', RAIL_TONE[said.tone])} title={state}>{state}</span>
      {action}
      <span className={cn('ml-auto inline-flex flex-none items-center gap-1 font-mono text-[11px]', cut ? RAIL_TONE.hold : 'text-rail-ink-2', !intent.machine && 'font-sans italic')} data-machine="" title={cut ?? undefined}>
        <Monitor aria-hidden size={11} strokeWidth={1.5} />
        {intent.machine ? (machine ? visible(machine.name) : intent.machine.slice(0, 8)) : t('noMachine')}
      </span>
    </span>
  )
  return (
    <div
      className={cn('row relative mx-2 my-px rounded-sm', picked && PICKED, dragOver && 'shadow-[inset_0_2px_0_var(--rail-ink-2)]')}
      data-intent={name}
      draggable={draggable}
      onDragStart={e => {
        e.dataTransfer.effectAllowed = 'move'
        e.dataTransfer.setData('text/plain', intent.id)
        onDragStart?.()
      }}
      onDragEnd={onDragEnd}
      onDragOver={e => {
        if (dragOver) e.preventDefault()
      }}
      onDrop={e => {
        e.preventDefault()
        onDrop?.()
      }}
    >
      <button
        type="button"
        aria-current={picked ? 'page' : undefined}
        className="row-main flex w-full flex-col gap-0.5 rounded-sm px-2 py-[5px] text-left"
        onClick={() => go({ kind: 'intent', project: intent.project, intent: intent.id })}
        onKeyDown={e => {
          if (!e.altKey || (e.key !== 'ArrowUp' && e.key !== 'ArrowDown')) return
          e.preventDefault()
          const by = e.key === 'ArrowUp' ? -1 : 1
          if (picked && move) move(by)
          else focusRow(e.currentTarget, by)
        }}
      >
        <span className="flex min-w-0 items-center gap-1.5">
          <span className="flex-none font-mono text-xs text-rail-ink-2">{name}</span>
          <span className={cn('picked-title min-w-0 truncate text-sm', !picked && 'text-[color-mix(in_oklch,var(--rail-ink)_88%,var(--rail))]')} lang={contentLang(intent.title)}>
            {visible(intent.title)}
          </span>
          <SizeMark size={intent.size} />
          <NeedNumber count={intent.needs} className="ml-auto" />
        </span>
        {!picked && line()}
      </button>
      {note}
      {picked && <PickedLines line={line} button={said.button} intent={intent} machines={machines} />}
    </div>
  )
}

/**
 * An intent's size after its title (decision 130): quiet, 10 px mono in the column's second
 * ink, no box and no colour, since no rule reads it; nothing when the intent has none.
 */
export function SizeMark({ size }: { size: Size | null }) {
  if (size === null) return null
  return (
    <span className="flex-none font-mono text-[10px] text-rail-ink-2" data-size={size}>
      {size}
    </span>
  )
}

/**
 * What the picked row opens to: its teamlead, its state's own action, its menu. Its read
 * failed: the frame with "try again", and no action that its state would decide, but a menu
 * open by then and what was chosen in it stay. W13 from the state line and from the menu is one
 * action, one at a time.
 */
function PickedLines({ intent, machines, button, line }: { line: (action?: ReactNode) => ReactNode; button?: Act; intent: IntentLine; machines: Machine[] }) {
  const { t, lang } = useProjectsText()
  const live = useLive(`picked:${intent.id}`, ['work', 'agents'], life => pickedIntent(intent.id, life))
  const [act, setAct] = useState<Act | null>(null)
  const { t: say } = useAgentsText()
  const cause = useCause()
  const again = useAct()
  const failed = live.error !== undefined && live.data === undefined
  const lead = live.data
  const note = lead && agentLine(lead, id => id).note
  const acts = failed ? [] : intent.acts
  const own = button && acts.includes(button) ? button : null
  const run = (a: Act) => {
    if (a !== 'start_again') return setAct(a)
    // W13 asks nothing: in place, one at a time.
    void again.run(() => calls.startTeamAgain(intent.id))
  }
  return (
    <div className={cn('px-2 pb-1.5', !failed && 'flex flex-col gap-1')}>
      {line(own && (
        <button type="button" className={cn(RAIL_ACT, 'flex-none text-[11px]')} data-act={own} disabled={own === 'start_again' && again.busy} onClick={() => run(own)}>
          {t(`acts.${own}`)}
        </button>
      ))}
      {/* Where "start again" would be: why its machine's removal rules it out, and the way out. */}
      {note && <p className="text-xs text-rail-ink-2" data-note="">{visible(say(note.key as never, written(note.values, lang, cause)))}</p>}
      <div className="flex flex-wrap items-center gap-1.5 text-[11px] text-rail-ink-2">
        {lead && (
          <button
            type="button"
            className="inline-flex items-center gap-1 rounded-sm border border-rail-line px-1.5 text-rail-ink hover:bg-rail-2"
            onClick={() => go({ kind: 'intent', project: intent.project, intent: intent.id, view: 'agents', agent: lead.id })}
          >
            {visible(lead.name)}
            <span className="text-rail-ink-2">· {t('teamlead')}</span>
          </button>
        )}
        <ActionMenu
          busy={again.busy}
          align="start"
          className="w-48"
          trigger={
            <button type="button" aria-label={t('intentMenu', { name: `i${intent.no}` })} className="ml-auto flex h-5 w-6 items-center justify-center rounded-[5px] text-rail-ink-2 hover:bg-rail-2 hover:text-rail-ink">
              <Ellipsis aria-hidden size={14} />
            </button>
          }
          items={
            acts.length > 0
              ? acts.map(a => (
                  <ActionItem key={a} writes={a === 'start_again'} onAct={() => run(a)}>
                    {t(`acts.${a}`)}
                  </ActionItem>
                ))
              : null
          }
        />
      </div>
      {failed && <FailedRead error={live.error} retry={live.retry} dark />}
      {again.error !== null && <RefusalLine error={again.error} dark />}
      {act && <IntentAct act={act} intent={intent} machines={machines} ran={lead?.harness} onClose={() => setAct(null)} />}
    </div>
  )
}
