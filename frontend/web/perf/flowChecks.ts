// The graph's blocking tiers (perf.md 2); the other frame statistics describe the run.
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { p95 } from './measure'

export function flowPanFrames(positions: string[], ends: number[]) {
  if (positions.length !== 6) throw new Error('incomplete positions for the five two-second segments')
  for (let i = 1; i < positions.length; i++) {
    if (positions[i] === positions[i - 1]) throw new Error(`graph did not move in segment ${i}`)
  }
  const frames = ends.map((end, i) => end - (ends[i - 1] ?? 0))
  const max = Math.max(...frames)
  // A window loses a frame only when its start crosses that frame.
  let worstFps = Infinity
  for (const start of [0, ...ends]) {
    if (start + 1000 > ends[ends.length - 1]!) break
    worstFps = Math.min(worstFps, ends.filter(end => start < end && end <= start + 1000).length)
  }
  return { max, worstFps, reported_only: { frames: frames.length, over25: frames.filter(f => f > 25).length } }
}

export function checkFlowPan({ max, worstFps }: ReturnType<typeof flowPanFrames>) {
  if (max > 100) throw new Error(`longest frame was ${max} ms (limit 100 ms)`)
  if (worstFps < 30) throw new Error(`fewest frames in one second: ${worstFps} (minimum 30 frames)`)
}

export function checkFlowReads(intent: string, paths: string[]) {
  const detail = `/api/intents/${encodeURIComponent(intent)}`
  const tasks = `${detail}/tasks`
  if (!paths.includes(tasks)) throw new Error('no task read for the open flow')
  for (const path of paths) {
    if (path !== tasks && path !== detail) throw new Error(`unexpected read for a task change: ${path}`)
  }
}

export function checkFlowTiming(samples: number[]) {
  const ms = p95(samples)
  if (ms > 1000) throw new Error(`partial refresh p95 was ${ms} ms (limit 1000 ms)`)
}

/** Watch the complete request URL: chat and agent lists name their intent in the query. */
export function readsOfIntent(id: string, seen: string[]) {
  return (request: { url(): string; method(): string }) => {
    const url = new URL(request.url())
    if (request.method() !== 'GET' || !url.pathname.startsWith('/api/')) return
    if (url.pathname.split('/').includes(id) || url.searchParams.get('intent') === id || url.searchParams.get('place') === `intent:${id}`) {
      seen.push(url.pathname + url.search)
    }
  }
}

/** Installed in the page before the triggering write. Record the first frame with the delivered node. */
export function watchDeliveredNode(id: string) {
  performance.clearMarks('delivered-node')
  const watch = new MutationObserver(() => {
    if (!document.querySelector(`.fnode[data-task="${CSS.escape(id)}"][data-look="done"]`)) return
    watch.disconnect()
    requestAnimationFrame(() => performance.mark('delivered-node'))
  })
  watch.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ['data-look'] })
}

/** Elapsed time from the committed task's UTC timestamp to the page's frame, on the same machine. */
export function deliveryToFrame(data: string, id: string, drawn: number) {
  const db = new DatabaseSync(join(data, 'workriver.sqlite'), { readOnly: true })
  try {
    const row = db.prepare("SELECT updated_at FROM task WHERE id = ? AND state = 'delivered'").get(id)
    const elapsed = drawn - Date.parse(String(row?.updated_at))
    if (!Number.isFinite(elapsed) || elapsed < 0) throw new Error(`Invalid delivery timing for task ${id}`)
    return elapsed
  } finally {
    db.close()
  }
}
