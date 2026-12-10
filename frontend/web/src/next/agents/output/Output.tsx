// An agent's output (page.md 5.3, R13), beside the list: at its top the agent's task or "no
// task", what waits for it, its processes; then its rows, windowed, opened at the end, older pages read as the list nears its
// top, new rows read on the output notice (reads.ts); the list holds its bottom until the
// reader moves it away. The rows are the harness's text, drawn as text (Rows.tsx).
import { useEffect, useMemo, useRef, useState } from 'react'
import { Virtuoso } from 'react-virtuoso'
import * as calls from '../../api/calls'
import type { Reader } from '../../api/live'
import type { Agent, Task } from '../../api/types'
import { useLiveContext } from '../../api/useLive'
import { FailedRead, isNotHere, NotHere, Placeholder } from '../../app/frames'
import { itsTask, type NameOf } from '../line'
import { useAgentsText } from '../text'
import { blocks, type Block } from './blocks'
import type { Held } from './held'
import { OutputReads } from './reads'
import { Processes } from './Processes'
import { BlockRow } from './Rows'
import { Waiting } from './Waiting'

/** How near the top of the list a drawn block reads the next older page. */
const NEAR = 10

export function Output({ agent, tasks, intentNo, nameOf, waiting, onWaiting, onMessage }: {
  agent: Agent
  tasks: Task[]
  intentNo: number
  nameOf: NameOf
  /** Whether its waiting list is open, as the view holds it ("3 waiting" on its line opens it). */
  waiting: boolean
  onWaiting: (open: boolean) => void
  onMessage: (message: string) => void
}) {
  const { t } = useAgentsText()
  const live = useLiveContext()
  const [shown, setShown] = useState<{ held?: Held; error?: unknown }>({})
  const reads = useRef<OutputReads | null>(null)
  const reader = useRef<Reader | null>(null)
  useEffect(() => {
    let alive = true
    const r = new OutputReads({ read: way => calls.output(agent.id, way), again: () => reader.current?.poke() }, (held, error) => alive && setShown({ held, error }))
    reads.current = r
    reader.current = live.open({ kinds: ['output'], read: life => r.read(life) })
    return () => {
      alive = false
      r.close()
      live.closeView(reader.current!)
      reader.current = null
    }
  }, [live, agent.id])
  const task = itsTask(agent, tasks)
  const { held, error } = shown
  return (
    <div className="flex h-full min-h-0 flex-col" data-output={agent.id}>
      <p className="flex-none border-b border-line px-4 py-2 text-xs text-ink-2" data-its-task={task?.id ?? ''}>
        {task ? (
          <span className="inline-flex gap-1.5">
            <span className="rounded-sm bg-sunken px-1 font-mono">{`i${intentNo}#${task.no}`}</span>
            <span className="text-ink">{task.title}</span>
          </span>
        ) : (
          t('out.noTask')
        )}
      </p>
      <Waiting agent={agent} open={waiting} onOpen={onWaiting} nameOf={nameOf} onMessage={onMessage} />
      <Processes agent={agent} />
      {held === undefined ? (
        error === undefined ? (
          <Placeholder />
        ) : isNotHere(error) ? (
          <NotHere />
        ) : (
          <FailedRead error={error} retry={() => reader.current?.poke()} />
        )
      ) : (
        <List key={held.made} held={held} agent={agent} onMessage={onMessage} older={first => void reads.current?.older(first)} />
      )}
    </div>
  )
}

function List({ held, agent, onMessage, older }: { held: Held; agent: Agent; onMessage: (m: string) => void; older: (first: number) => void }) {
  const { t } = useAgentsText()
  const drawn = useMemo(() => blocks(held.items), [held.items])
  const first = useFirst(drawn)
  const [scroller, setScroller] = useState<HTMLElement | null>(null)
  useBottom(scroller)
  if (drawn.length === 0)
    return (
      <p className="px-4 py-6 text-sm text-ink-2" data-output-list="" data-count={0}>
        {t('out.empty')}
      </p>
    )
  return (
    <div className="min-h-0 flex-1" data-output-list="" data-count={drawn.length} role="log" aria-label={t('out.list', { name: agent.name })}>
      <Virtuoso
        style={{ height: '100%' }}
        data={drawn}
        firstItemIndex={first}
        initialTopMostItemIndex={{ index: drawn.length - 1, align: 'end' }}
        alignToBottom
        scrollerRef={e => setScroller(e instanceof HTMLElement ? e : null)}
        defaultItemHeight={32}
        computeItemKey={(_, b) => b.from}
        rangeChanged={r => {
          if (r.startIndex - first < NEAR) older(held.items[0]!.seq)
        }}
        itemContent={(_, b) => <BlockRow b={b} agent={agent.id} onMessage={onMessage} />}
      />
    </div>
  )
}

/** The keys that scroll a list that has the focus. */
const SCROLLING_KEYS = new Set(['ArrowUp', 'ArrowDown', 'PageUp', 'PageDown', 'Home', 'End', ' '])

/**
 * The list holds its bottom while the reader has not moved it away (as the conversation's, page
 * 3.4): whenever its rows or its view change size (rows that came, a block that grew, rows
 * measured however late) it is put at its real bottom again. A move away is the reader's when
 * it follows a turn of the wheel, a touch moving on the list or a key in it, or while a pointer
 * is held on it (its bar); the reader at the bottom again holds it again. The virtual list's own
 * following holds only while it sees the bottom when rows come, which a block measured taller
 * than estimated takes from it.
 */
function useBottom(scroller: HTMLElement | null) {
  useEffect(() => {
    if (!scroller) return
    let bottom = true
    let moved = false
    let held = false
    const input = () => (moved = true)
    const key = (e: KeyboardEvent) => {
      if (SCROLLING_KEYS.has(e.key)) moved = true
    }
    const down = () => (held = true)
    const up = () => (held = false)
    const scrolled = () => {
      if (scroller.scrollHeight - scroller.clientHeight - scroller.scrollTop <= 1) bottom = true
      else if (moved || held) {
        bottom = false
        moved = false
      }
    }
    const sized = new ResizeObserver(() => {
      if (!bottom) return
      moved = false
      scroller.scrollTop = scroller.scrollHeight
    })
    // The rows' box by its border: rows not drawn yet are the virtual list's padding.
    sized.observe(scroller)
    const rows = scroller.querySelector('[data-testid="virtuoso-item-list"]')
    if (rows) sized.observe(rows, { box: 'border-box' })
    scroller.addEventListener('scroll', scrolled, { passive: true })
    scroller.addEventListener('wheel', input, { passive: true })
    scroller.addEventListener('touchmove', input, { passive: true })
    scroller.addEventListener('keydown', key)
    scroller.addEventListener('pointerdown', down)
    window.addEventListener('pointerup', up)
    window.addEventListener('pointercancel', up)
    return () => {
      sized.disconnect()
      scroller.removeEventListener('scroll', scrolled)
      scroller.removeEventListener('wheel', input)
      scroller.removeEventListener('touchmove', input)
      scroller.removeEventListener('keydown', key)
      scroller.removeEventListener('pointerdown', down)
      window.removeEventListener('pointerup', up)
      window.removeEventListener('pointercancel', up)
    }
  }, [scroller])
}

/** The virtual list's first index: down by the blocks that came above the block that was first. */
function useFirst(drawn: Block[]): number {
  const was = useRef<{ first: number; from: number } | null>(null)
  const w = was.current
  let first = 1_000_000_000
  if (w !== null && drawn.length > 0) {
    // The block that holds the row that was first: the last that starts at or before it.
    let at = 0
    for (let k = 0; k < drawn.length && drawn[k]!.from <= w.from; k++) at = k
    first = w.first - at
  }
  useEffect(() => {
    if (drawn.length > 0) was.current = { first, from: drawn[0]!.from }
  })
  return first
}
