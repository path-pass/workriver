// An intent's flow (page.md 5.1, 21.4's P3): at the top its goal and delegation note, folded
// to two lines, and a finished team's handoff; under them the line key; then one DAG of every task, top to bottom, laid out in
// a worker with a quiet placeholder until it comes. A click on a node picks it and sets the
// address's `task` (3.3); an address that names a task picks its node and scrolls it into view.
// The task's panel is under the graph (detail/, 5.1a), its thread in the right column.
//
// The page's marks (perf.md 5, `?perf=1`): `flow:data` when the tasks' read first answered,
// `flow:drawn` when the graph is first drawn from it.
import { memo, StrictMode, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { Handle, MiniMap, Position, ReactFlow, ReactFlowProvider, useReactFlow, useStore, type AriaLabelConfig, type NodeProps } from '@xyflow/react'
import { visible } from '@/content/visible'
import { Who } from '@/agents/Mark'
import { contentLang } from '@/i18n'
import { useResize } from '@/lib/useResize'
import { cn } from '@/lib/utils'
import * as calls from '../api/calls'
import type { Agent, IntentOne, TaskRow, TeamState } from '../api/wire'
import { useLive } from '../api/useLive'
import type { Address } from '../app/address'
import { useWidth } from '../app/Columns'
import { FailedRead, Placeholder } from '../app/frames'
import { Icon, Mark } from '@/ui/Icon'
import { Button } from '@/ui/primitives/button'
import { Popover, PopoverContent, PopoverTrigger } from '@/ui/primitives/popover'
import { TooltipProvider } from '@/ui/primitives/tooltip'
import { Tip } from '@/ui/Tip'
import { perfMark } from '../app/perf'
import { go } from '../app/route'
import { looseOf, ownersOf, useCommits, type LooseCommit } from './commits'
import { branchTail, H, shapeOf, taskName, W, type Positions } from './graph'
import { LAYOUT_BOUND_MS, LayoutTimedOut, useLaidOut, type LayoutState } from './laid'
import { useEscape } from '../lib/escape'
import { Handoff } from './Handoff'
import { kindIcon, kindName, kindShort, looseName } from './kinds'
import { LineKey } from './LineKey'
import { drawingOf, looseNodes, type EdgeCache, type FlowNode, type NodeCache } from './nodes'
import { useEnded } from './detail/ended'
import { LoosePanel } from './detail/Loose'
import { TaskPanel } from './detail/Panel'
import { useIntentText } from './text'
import './flow.css'

type IntentAddress = Extract<Address, { kind: 'intent' }>

export function Flow({ address, parts }: { address: IntentAddress; parts: IntentOne }) {
  const [pickedLine, setPickedLine] = useState<string | null>(null)
  // Esc shows every line again.
  useEscape('line', () => setPickedLine(null), pickedLine !== null)
  const lines = parts.lines ?? []
  return (
    // What stands over the graph can be long: the column scrolls then, and the graph and the panel keep their least.
    <div className="flex min-h-0 flex-1 flex-col overflow-x-hidden overflow-y-auto" data-flow="">
      <div className="flex flex-none items-start gap-2 border-b border-line px-5 py-2 text-xs text-ink-2">
        <Goal goal={parts.intent.goal} note={parts.intent.brief} />
        <Legend />
      </div>
      {parts.team?.state === 'finished' && parts.team.handoff && <Handoff key={parts.team.handoff} project={address.project} message={parts.team.handoff} of="team" />}
      <LineKey project={address.project} lines={lines} requests={parts.merge_requests ?? []} picked={pickedLine} pick={l => setPickedLine(p => (p === l ? null : l))} ends={parts.intent.state === 'delegated' && parts.team?.state === 'working'} />
      <Tasks address={address} intentNo={parts.intent.no} intent={parts.intent} team={parts.team?.state} lines={lines} pickedLine={pickedLine} />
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
    <div className="flex min-w-0 flex-1 items-start gap-2" data-goal="">
      <div ref={box} className={cn('min-w-0 flex-1 whitespace-pre-line', !open && 'line-clamp-2')}>
        <b className="font-semibold text-ink">{t('goal')}</b>{' '}
        <span lang={contentLang(goal)}>{visible(goal)}</span>
        {note && (
          <>
            {'\n'}
            <b className="font-semibold text-ink">{t('note')}</b>{' '}
            <span lang={contentLang(note)}>{visible(note)}</span>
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

/** What the graph's lines mean, opened by the user's press, over the goal's row; it wraps on a narrow page. */
function Legend() {
  const { t } = useIntentText()
  return (
    <Popover>
      <PopoverTrigger className="flex-none text-ink-2 underline decoration-dotted underline-offset-[3px] hover:text-ink" data-legend="">{t('graph.key')}</PopoverTrigger>
      <PopoverContent side="left" align="start" alignOffset={-6} className="w-auto max-w-(--radix-popover-content-available-width) flex-row flex-wrap gap-x-4 gap-y-1 px-2.5 py-1.5 text-xs whitespace-nowrap text-ink-2" aria-label={t('graph.key')}>
        {(['main', 'also', 'flowing', 'waits', 'flowed'] as const).map(k => <span key={k} className="edge-key"><i className={k} />{t(`graph.lines.${k}`)}</span>)}
      </PopoverContent>
    </Popover>
  )
}

/** The tasks' read and the agents' (their marks), then the graph. */
function Tasks({ address, intentNo, intent, team, lines, pickedLine }: { address: IntentAddress; intentNo: number; intent: IntentOne['intent']; team: TeamState | undefined; lines: NonNullable<IntentOne['lines']>; pickedLine: string | null }) {
  const tasks = useLive(`flow:${address.intent}`, ['work'], () => calls.tasks(address.intent))
  const agents = useLive(`flow-agents:${address.intent}`, ['agents'], () => calls.liveAgents(address.project, address.intent))
  useEnded(address.intent, { intent: intent.state, team }, tasks.data)
  const commits = useCommits(address.intent, useMemo(() => lines.filter(l => l.state === 'open'), [lines]), tasks.data)
  const loose = useMemo(() => (commits && tasks.data ? looseOf(commits, ownersOf(tasks.data, intentNo), tasks.data) : []), [commits, tasks.data, intentNo])
  const first = useRef(true)
  useEffect(() => {
    if (tasks.data && first.current) {
      first.current = false
      perfMark('flow:data')
    }
  }, [tasks.data])
  const narrow = useWidth() === 'narrow'
  const graph =
    tasks.data !== undefined ? <Graph address={address} intentNo={intentNo} lines={lines} tasks={tasks.data} loose={loose} agents={agents.data} pickedLine={pickedLine} />
    : tasks.error !== undefined ? <FailedRead error={tasks.error} retry={tasks.retry} />
    : <Placeholder rows={4} />
  const picked = address.task ?? address.commit
  const failed = tasks.error === undefined ? undefined : { error: tasks.error, retry: tasks.retry }
  const least = narrow && picked ? PANEL_MIN : GRAPH_MIN + (picked ? PANEL_MIN : 0)
  return (
    <div className="flex flex-1 flex-col" style={{ minHeight: least }}>
      {/* One column at a time: the panel takes the graph's place (page.md 13). */}
      {!(narrow && picked) && <div className="flex min-h-0 flex-1 flex-col">{graph}</div>}
      {picked && (
        <Under whole={narrow}>
          {address.task ? <TaskPanel key={address.task} address={address} task={address.task} intentNo={intentNo} decider={intent.findings} intent={intent.state} team={team} lines={lines} rows={tasks.data} commits={commits} failed={failed} narrow={narrow} />
            : <LoosePanel key={picked} address={address} hash={picked} intentNo={intentNo} lines={lines} rows={tasks.data} commits={commits} failed={failed} narrow={narrow} />}
        </Under>
      )}
    </div>
  )
}

/** The least height of the graph, and of the panel under it. */
const GRAPH_MIN = 120, PANEL_MIN = 236

/** The panel's place under the graph: 55 % of the height until its edge is moved, then what this browser remembers. */
function Under({ whole, children }: { whole: boolean; children: ReactNode }) {
  const { t } = useIntentText()
  const box = useRef<HTMLDivElement>(null)
  const most = () => Math.max(PANEL_MIN, (box.current?.parentElement?.clientHeight ?? window.innerHeight) - GRAPH_MIN)
  const { handle } = useResize({ key: 'workriver.next.task-panel', variable: '--next-task-h', min: PANEL_MIN, max: most, edge: 'top' })
  return (
    <div
      ref={box}
      className={cn('relative flex flex-col', whole ? 'min-h-0 flex-1' : 'flex-none')}
      style={whole ? undefined : { height: 'var(--next-task-h, 55%)', maxHeight: `calc(100% - ${GRAPH_MIN}px)`, minHeight: PANEL_MIN }}
      data-task-place=""
    >
      {!whole && <div {...handle} aria-label={t('task.resize')} className="absolute inset-x-0 -top-1 z-10 h-2 cursor-row-resize" />}
      {children}
    </div>
  )
}

const nodeTypes = { task: memo(TaskNode) }

function Graph({ address, intentNo, lines, tasks, loose, agents, pickedLine }: { address: IntentAddress; intentNo: number; lines: NonNullable<IntentOne['lines']>; tasks: TaskRow[]; loose: LooseCommit[]; agents: Agent[] | undefined; pickedLine: string | null }) {
  const { t } = useIntentText()
  const shape = useMemo(() => shapeOf(tasks), [tasks])
  const { picture, state, retry } = useLaidOut(shape)
  const caches = useRef({ nodes: new Map() as NodeCache, edges: new Map() as EdgeCache, loose: new Map() as NodeCache })
  const branches = useMemo(() => new Map(lines.map(l => [l.id, l.branch])), [lines])
  const byAgent = useMemo(() => new Map((agents ?? []).map(a => [a.id, a])), [agents])
  const picked = address.task ?? address.commit ?? null
  const aria = useMemo(() => flowAria(t), [t])
  const edgeWords = useMemo(() => ({ role: t('graph.aria.edge'), label: (a: TaskRow, b: TaskRow, main: boolean) => t(main ? 'graph.aria.edgeMain' : 'graph.aria.edgeAlso', { before: taskName(intentNo, a), after: taskName(intentNo, b) }) }), [t, intentNo])
  const { nodes, edges } = useMemo(
    () => {
      const around = { intentNo, branchOf: (l: string) => branches.get(l) ?? null, agents: byAgent, picked, pickedLine, nodeRole: t('graph.aria.node') }
      const drawn = drawingOf(picture, tasks, around, edgeWords, caches.current)
      return { ...drawn, nodes: [...drawn.nodes, ...(picture ? looseNodes(loose, picture.pos, around, caches.current.loose) : [])] }
    },
    [picture, tasks, loose, intentNo, branches, byAgent, picked, pickedLine, t, edgeWords],
  )
  if (tasks.length === 0) return <p className="px-6 py-8 text-sm text-ink-2">{t('graph.empty')}</p>
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <LayoutLine state={state} retry={retry} />
      {picture ? (
        <Canvas count={nodes.length}>
          <ReactFlow
            nodes={nodes}
            edges={edges}
            nodeTypes={nodeTypes}
            defaultViewport={origin(picture.pos)}
            minZoom={0.1}
            maxZoom={1.5}
            onlyRenderVisibleElements
            nodesDraggable={false}
            nodesConnectable={false}
            // The node's button is its one stop for the keyboard.
            nodesFocusable={false}
            edgesFocusable={false}
            elementsSelectable={false}
            panOnScroll
            zoomOnScroll={false}
            zoomOnDoubleClick={false}
            ariaLabelConfig={aria}
            onNodeClick={(_, n) => go({ kind: 'intent', project: address.project, intent: address.intent, view: 'flow', ...(n.data.look === 'loose' || n.data.look === 'quiet' ? { commit: n.id } : { task: n.id }) })}
          >
            <MiniMap pannable nodeClassName={n => `mini-${(n.data as FlowNode['data']).look}`} />
            <Center id={picked} pos={nodes.find(n => n.id === picked)?.position} />
          </ReactFlow>
        </Canvas>
      ) : (
        state.kind === 'waiting' && <Placeholder rows={4} />
      )}
    </div>
  )
}

/**
 * React Flow synchronously flushes its store when its nodes are measured. Give it its own
 * root so that flush cannot mount the channel or renew the line key's observer mid-delivery.
 */
function Canvas({ count, children }: { count: number; children: ReactNode }) {
  const { t } = useIntentText()
  const host = useRef<HTMLDivElement>(null)
  const root = useRef<Root | null>(null)
  useLayoutEffect(() => {
    root.current ??= createRoot(host.current!)
    root.current.render(
      <StrictMode>
        <TooltipProvider delayDuration={400}>
          <ReactFlowProvider>{children}</ReactFlowProvider>
        </TooltipProvider>
      </StrictMode>,
    )
  }, [children])
  useLayoutEffect(() => () => {
    // Unmount outside the parent commit. Strict Mode reattaches the ref in that same commit.
    queueMicrotask(() => {
      if (!host.current) root.current?.unmount()
    })
  }, [])
  return <div ref={host} className="flow-graph relative min-h-0 flex-1" aria-label={t('graph.label')} data-graph="" data-nodes={count} />
}

/** The viewport that shows the picture's top left corner with a margin. */
function origin(pos: Positions) {
  let minX = Infinity, minY = Infinity
  for (const p of pos.values()) {
    minX = Math.min(minX, p.x)
    minY = Math.min(minY, p.y)
  }
  return { x: 24 - (Number.isFinite(minX) ? minX : 0), y: 24 - (Number.isFinite(minY) ? minY : 0), zoom: 1 }
}

/** What React Flow says to a screen reader, in the page's language, for a graph that is read only. */
export function flowAria(t: ReturnType<typeof useIntentText>['t']): Partial<AriaLabelConfig> {
  return {
    'node.a11yDescription.default': t('graph.aria.nodeHelp'),
    'node.a11yDescription.keyboardDisabled': t('graph.aria.nodeHelp'),
    'node.a11yDescription.ariaLiveMessage': () => t('graph.aria.moved'),
    'edge.a11yDescription.default': t('graph.aria.edgeHelp'),
    'minimap.ariaLabel': t('graph.aria.minimap'),
    'handle.ariaLabel': t('graph.aria.handle'),
  }
}

/** The layout's own state beside the picture: being laid out (quietly), or failed with a retry. */
export function LayoutLine({ state, retry }: { state: LayoutState; retry: () => void }) {
  const { t } = useIntentText()
  if (state.kind === 'done') return null
  if (state.kind === 'waiting')
    return (
      <p className="flex-none px-5 py-1 text-[11px] text-ink-2" role="status" data-layout="waiting">
        {t('graph.laying')}
      </p>
    )
  return (
    <div role="alert" className="flex flex-none items-center gap-2 border-b border-line px-5 py-1.5 text-xs text-ink" data-layout="failed">
      <span>{state.error instanceof LayoutTimedOut ? t('graph.timedOut', { s: LAYOUT_BOUND_MS / 1000 }) : t('graph.failed')}</span>
      <Button size="xs" variant="outline" onClick={retry}>
        {t('graph.retry')}
      </Button>
    </div>
  )
}

/** Scrolls the picked node into view when the address names one not fully in view, and when the graph's height changes (the panel opens, its edge is moved). */
function Center({ id, pos }: { id: string | null; pos: { x: number; y: number } | undefined }) {
  const flow = useReactFlow()
  const height = useStore(s => s.height)
  useEffect(() => {
    const frame = requestAnimationFrame(() => perfMark('flow:drawn'))
    return () => cancelAnimationFrame(frame)
  }, [])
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
  }, [flow, id, x, y, height])
  return null
}

/**
 * A task's node: its name in mono, its kind's icon and word (a reviewer's short one), its title (two lines at most), its line's branch, cut from
 * the left, and "blind"; the agent's mark. Its shape says its kind, its colour its state.
 */
export function TaskNode({ data }: NodeProps<FlowNode>) {
  const { t } = useIntentText()
  const loose = looseName(t, data.look)
  const [full, short] = loose ? [loose, loose] : [kindName(t, data), kindShort(t, data)]
  return (
    <>
      <Handle type="target" position={Position.Top} isConnectable={false} />
      {/* A reviewer's whole name, where the node has its short one. */}
      <Tip text={short === full ? null : full}>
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
          <Icon name={kindIcon(data, data.look)} className="size-3" />
          {short === full ? (
            <span className="kd">{full}</span>
          ) : (
            <span className="kd" data-short="">
              <span aria-hidden="true">{short}</span>
              <span className="sr-only">{full}</span>
            </span>
          )}
          {data.agent && <Who name={data.agent.name} live={data.agent.working} />}
        </span>
        <span className="tt" lang={contentLang(data.title)}>
          {visible(data.title)}
        </span>
        {(data.branch || data.blind || data.waits) && (
          <span className="foot">
            {data.branch && <span className="br">{visible(branchTail(data.branch))}</span>}
            {data.blind && <span className="bl">{t('graph.blind')}</span>}
            {data.waits && <span className="wu">{t('graph.waits')}</span>}
          </span>
        )}
        {/* Work handed in with no check run: information, not a call to act. */}
        {data.untested && <span className="untested"><Mark name="untested" label={t('evidence.none')} /></span>}
      </button>
      </Tip>
      <Handle type="source" position={Position.Bottom} isConnectable={false} />
    </>
  )
}
