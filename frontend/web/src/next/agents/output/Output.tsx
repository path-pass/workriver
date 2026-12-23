// An agent's output (page.md 5.3, R13), beside the list: at its top the agent's task or "no
// task", its processes, what waits for it; then its rows, windowed, opened at the end, older pages read as the list nears its
// top, new rows read on the output notice (reads.ts); the list holds its bottom until the
// reader moves it away. The rows are the harness's text, drawn as text (Rows.tsx).
import { useEffect, useMemo, useRef, useState } from 'react'
import { Virtuoso } from 'react-virtuoso'
import { visible } from '@/content/visible'
import * as calls from '../../api/calls'
import type { Reader } from '../../api/live'
import type { Agent, TaskRow } from '../../api/wire'
import { useLiveContext } from '../../api/useLive'
import { FailedRead, isNotHere, NotHere, Placeholder } from '../../app/frames'
import { Opened } from '../../chat/opened'
import { usePlace, type Place } from '../../lib/place'
import { itsTask, type NameOf } from '../line'
import { useAgentsText } from '../text'
import { blockId, blocks, type Block } from './blocks'
import { rowKey, type Held } from './held'
import { OutputReads } from './reads'
import { Processes } from './Processes'
import { BlockRow } from './Rows'
import { Waiting } from './Waiting'

/** How near the top of the list a drawn block reads the next older page. */
const NEAR = 10

export function Output({ agent, tasks, intentNo, nameOf, waiting, onWaiting, onMessage }: {
  agent: Agent
  tasks: TaskRow[]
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
            <span className="text-ink">{visible(task.title)}</span>
          </span>
        ) : (
          t('out.noTask')
        )}
      </p>
      <Processes agent={agent} />
      <Waiting agent={agent} open={waiting} onOpen={onWaiting} nameOf={nameOf} onMessage={onMessage} />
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

function List({ held, agent, onMessage, older }: { held: Held; agent: Agent; onMessage: (m: string) => void; older: (first: string) => void }) {
  const { t } = useAgentsText()
  const [opened] = useState(() => new Opened())
  // Joining earlier deltas moves the displayed start of a reasoning block.
  // Its open state belongs to the first row we saw of that same item.
  const beginnings = useRef(new Map<string, number>())
  const drawn = useMemo(() => blocks(held.items, held.newer === undefined, beginnings.current), [held.items, held.newer])
  useEffect(() => {
    for (const b of drawn) if (b.kind === 'thinking') beginnings.current.set(b.id, b.first)
  }, [drawn])
  const visibleStart = useRef(0)
  const first = useFirst(drawn, visibleStart.current)
  const [scroller, setScroller] = useState<HTMLElement | null>(null)
  const place = useRef<Place>({ at: 'bottom' })
  const measured = usePlace(scroller, place)
  // Keep the reason inside the last measured block so it scrolls with the output.
  const stopped = held.stopped !== undefined && held.newer === undefined && (
    <p data-output-stopped="" className="px-4 py-1.5 text-xs wrap-anywhere text-ink-2">
      {t('out.unsent', { reason: held.stopped === 'source' ? t('out.source') : visible(held.stopped) })}
    </p>
  )
  if (drawn.length === 0)
    return (
      <div data-output-list="" data-count={0}>
        {stopped || <p className="px-4 py-6 text-sm text-ink-2">{t('out.empty')}</p>}
      </div>
    )
  return (
    <div className="min-h-0 flex-1" data-output-list="" data-count={drawn.length} role="log" aria-label={t('out.list', { name: visible(agent.name) })}>
      <Virtuoso
        style={{ height: '100%' }}
        data={drawn}
        firstItemIndex={first}
        // The end as the library's own 'LAST': the last row at each of its scrolls to its first
        // place, a reply that comes meanwhile included (Channel.tsx).
        initialTopMostItemIndex={{ index: 'LAST', align: 'end' }}
        alignToBottom
        totalListHeightChanged={measured}
        scrollerRef={e => setScroller(e instanceof HTMLElement ? e : null)}
        computeItemKey={(_, b) => blockId(b)}
        rangeChanged={r => {
          visibleStart.current = r.startIndex - first
          if (visibleStart.current < NEAR) older(rowKey(held.items[0]!))
        }}
        itemContent={(_, b) => (
          <>
            <BlockRow b={b} opened={opened} agent={agent.id} onMessage={onMessage} />
            {b === drawn.at(-1) && stopped}
          </>
        )}
      />
    </div>
  )
}

/** Keep the index of the first visible block, including when a late
 * start inserts rows between it and the beginning of the loaded list. */
function useFirst(drawn: Block[], visible: number): number {
  const was = useRef<{ first: number; blocks: Block[] } | null>(null)
  const w = was.current
  let first = w?.first ?? 1_000_000_000
  if (w && drawn !== w.blocks && drawn.length > w.blocks.length) {
    const index = w.blocks[visible] ? visible : 0
    const anchor = w.blocks[index]
    if (anchor) {
      const at = drawn.findIndex(b => blockId(b) === blockId(anchor))
      if (at > index) first -= at - index
    }
  }
  useEffect(() => {
    was.current = { first, blocks: drawn }
  })
  return first
}
