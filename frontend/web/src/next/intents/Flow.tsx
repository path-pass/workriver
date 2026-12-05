// An intent's flow (page.md 5.1, 21.4's P3): at the top its goal and delegation note, folded
// to two lines; under them the line key; then one DAG of every task, top to bottom, laid out in
// a worker with a quiet placeholder until it comes. A click on a node picks it and sets the
// address's `task` (3.3); an address that names a task picks its node and scrolls it into view.
// What the right column then shows of the task is P2b's.
//
// The page's marks (perf.md 5, `?perf=1`): `flow:data` when the tasks' read first answered,
// `flow:drawn` when the graph is first drawn from it.
import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { Handle, MiniMap, Position, ReactFlow, ReactFlowProvider, useReactFlow, type NodeProps } from '@xyflow/react'
import { Who } from '@/agents/Mark'
import { contentLang } from '@/i18n'
import { cn } from '@/lib/utils'
import * as calls from '../api/calls'
import type { Agent, IntentParts, Task } from '../api/types'
import { useLive } from '../api/useLive'
import type { Address } from '../app/address'
import { FailedRead, Placeholder } from '../app/frames'
import { perfMark } from '../app/perf'
import { go } from '../app/route'
import { branchTail, H, shapeOf, W } from './graph'
import { useLaidOut } from './laid'
import { LineKey } from './LineKey'
import { edgesOf, nodesOf, type EdgeCache, type FlowNode, type NodeCache } from './nodes'
import { useIntentText } from './text'
import './flow.css'

type IntentAddress = Extract<Address, { kind: 'intent' }>

export function Flow({ address, parts }: { address: IntentAddress; parts: IntentParts }) {
  const [pickedLine, setPickedLine] = useState<string | null>(null)
  // Esc shows every line again.
  useEffect(() => {
    if (pickedLine === null) return
    const off = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !e.defaultPrevented) setPickedLine(null)
    }
    window.addEventListener('keydown', off)
    return () => window.removeEventListener('keydown', off)
  }, [pickedLine])
  const lines = parts.lines ?? []
  return (
    <div className="flex min-h-0 flex-1 flex-col" data-flow="">
      <Goal goal={parts.intent.goal} note={parts.intent.brief} />
      <LineKey project={address.project} lines={lines} requests={parts.merge_requests ?? []} picked={pickedLine} pick={l => setPickedLine(p => (p === l ? null : l))} />
      <Tasks address={address} intentNo={parts.intent.no} lines={lines} pickedLine={pickedLine} />
    </div>
  )
}

/** The goal and the delegation note: their one place, folded to two lines with "more". */
function Goal({ goal, note }: { goal: string; note: string | null }) {
  const { t } = useIntentText()
  const [open, setOpen] = useState(false)
  const [over, setOver] = useState(false)
  const box = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    const el = box.current
    if (!el || open) return
    const measure = () => setOver(el.scrollHeight > el.clientHeight + 1)
    measure()
    const ro = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(measure)
    ro?.observe(el)
    return () => ro?.disconnect()
  }, [goal, note, open])
  return (
    <div className="flex flex-none items-start gap-2 border-b border-line px-5 py-2 text-xs text-ink-2" data-goal="">
      <div ref={box} className={cn('min-w-0 flex-1 whitespace-pre-line', !open && 'line-clamp-2')}>
        <b className="font-semibold text-ink">{t('goal')}</b>{' '}
        <span lang={contentLang(goal)}>{goal}</span>
        {note && (
          <>
            {'\n'}
            <b className="font-semibold text-ink">{t('note')}</b>{' '}
            <span lang={contentLang(note)}>{note}</span>
          </>
        )}
      </div>
      {(over || open) && (
        <button type="button" className="flex-none text-ink-2 underline decoration-dotted underline-offset-[3px] hover:text-ink" aria-expanded={open} onClick={() => setOpen(o => !o)}>
          {open ? t('less') : t('more')}
        </button>
      )}
    </div>
  )
}

/** The tasks' read and the agents' (their marks), then the graph. */
function Tasks({ address, intentNo, lines, pickedLine }: { address: IntentAddress; intentNo: number; lines: NonNullable<IntentParts['lines']>; pickedLine: string | null }) {
  const place = { project: address.project, intent: address.intent }
  const tasks = useLive(`flow:${address.intent}`, ['work'], place, life => calls.tasks(address.intent, life))
  const agents = useLive(`flow-agents:${address.intent}`, ['agents'], place, life => calls.liveAgents(address.project, life, address.intent))
  const first = useRef(true)
  useEffect(() => {
    if (tasks.data && first.current) {
      first.current = false
      perfMark('flow:data')
    }
  }, [tasks.data])
  if (tasks.error !== undefined && tasks.data === undefined) return <FailedRead error={tasks.error} retry={tasks.retry} />
  if (tasks.data === undefined) return <Placeholder rows={4} />
  return (
    <ReactFlowProvider>
      <Graph address={address} intentNo={intentNo} lines={lines} tasks={tasks.data} agents={agents.data} pickedLine={pickedLine} />
    </ReactFlowProvider>
  )
}

const nodeTypes = { task: memo(TaskNode) }

function Graph({ address, intentNo, lines, tasks, agents, pickedLine }: { address: IntentAddress; intentNo: number; lines: NonNullable<IntentParts['lines']>; tasks: Task[]; agents: Agent[] | undefined; pickedLine: string | null }) {
  const { t } = useIntentText()
  const shape = useMemo(() => shapeOf(tasks), [tasks])
  const { laid, error, retry } = useLaidOut(shape)
  const nodeCache = useRef<NodeCache>(new Map())
  const edgeCache = useRef<EdgeCache>(new Map())
  const branches = useMemo(() => new Map(lines.map(l => [l.id, l.branch ?? l.title])), [lines])
  const byAgent = useMemo(() => new Map((agents ?? []).map(a => [a.id, a])), [agents])
  const picked = address.task ?? null
  const nodes = useMemo(
    () => (laid ? nodesOf(tasks, laid.pos, { intentNo, branchOf: l => branches.get(l) ?? null, agents: byAgent, picked, pickedLine }, nodeCache.current) : []),
    [laid, tasks, intentNo, branches, byAgent, picked, pickedLine],
  )
  const edges = useMemo(() => (laid ? edgesOf(shape, tasks, laid.pos, pickedLine, edgeCache.current) : []), [laid, shape, tasks, pickedLine])
  const drawn = useRef(false)
  useEffect(() => {
    if (!laid || drawn.current) return
    drawn.current = true
    requestAnimationFrame(() => perfMark('flow:drawn'))
  }, [laid])
  if (tasks.length === 0) return <p className="px-6 py-8 text-sm text-ink-2">{t('graph.empty')}</p>
  if (!laid) return error !== undefined ? <FailedRead error={error} retry={retry} /> : <Placeholder rows={4} />
  let minX = Infinity, minY = Infinity
  for (const p of laid.pos.values()) {
    minX = Math.min(minX, p.x)
    minY = Math.min(minY, p.y)
  }
  return (
    <div className="flow-graph relative min-h-0 flex-1" aria-label={t('graph.label')} data-graph="" data-nodes={nodes.length}>
      <ReactFlow
        nodes={nodes}
        edges={edges}
        nodeTypes={nodeTypes}
        defaultViewport={{ x: 24 - minX, y: 24 - minY, zoom: 1 }}
        minZoom={0.1}
        maxZoom={1.5}
        onlyRenderVisibleElements
        nodesDraggable={false}
        nodesConnectable={false}
        elementsSelectable={false}
        panOnScroll
        zoomOnScroll={false}
        zoomOnDoubleClick={false}
        onNodeClick={(_, n) => go({ ...address, task: n.id })}
      >
        <MiniMap pannable nodeClassName={n => `mini-${(n.data as FlowNode['data']).look}`} />
        <Center id={picked} pos={picked ? laid.pos.get(picked) : undefined} />
      </ReactFlow>
    </div>
  )
}

/** Scrolls the picked node into view when the address names one not fully in view. */
function Center({ id, pos }: { id: string | null; pos: { x: number; y: number } | undefined }) {
  const flow = useReactFlow()
  const { x, y } = pos ?? { x: NaN, y: NaN }
  useEffect(() => {
    if (id === null || Number.isNaN(x)) return
    const el = document.querySelector('.flow-graph .react-flow')
    if (!el) return
    const v = flow.getViewport()
    const r = el.getBoundingClientRect()
    const left = x * v.zoom + v.x, top = y * v.zoom + v.y
    const inView = left >= 0 && top >= 0 && left + W * v.zoom <= r.width && top + H * v.zoom <= r.height
    if (!inView) void flow.setCenter(x + W / 2, y + H / 2, { zoom: v.zoom })
  }, [flow, id, x, y])
  return null
}

/**
 * A task's node: its name in mono, its title (two lines at most), its line's branch, cut from
 * the left; the agent's mark, or "blind". Its shape says its kind, its colour its state.
 */
function TaskNode({ data }: NodeProps<FlowNode>) {
  const { t } = useIntentText()
  return (
    <>
      <Handle type="target" position={Position.Top} isConnectable={false} />
      <button
        type="button"
        className="fnode"
        data-task={data.task}
        data-name={data.name}
        data-kind={data.kind}
        data-look={data.look}
        data-mark={data.mark ?? undefined}
        aria-pressed={data.picked}
        // Its click, by the mouse or the keyboard, reaches React Flow's node: that picks it.
      >
        <span className="nt">
          <span className="nm">{data.name}</span>
          {data.blind && <span className="bl">{t('graph.blind')}</span>}
          {data.agent && <Who name={data.agent.name} live={data.agent.working} />}
        </span>
        <span className="tt" lang={contentLang(data.title)}>
          {data.title}
        </span>
        {data.branch && <span className="br">{branchTail(data.branch)}</span>}
      </button>
      <Handle type="source" position={Position.Bottom} isConnectable={false} />
    </>
  )
}
