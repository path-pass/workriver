// The graph's blocking tiers (perf.md 2); the other frame statistics describe the run.
import { p95 } from './measure'

export function checkFlowPan(positions: string[], ends: number[]) {
  if (positions.length !== 6) throw new Error('incomplete positions for the five two-second segments')
  for (let i = 1; i < positions.length; i++) {
    if (positions[i] === positions[i - 1]) throw new Error(`graph did not move in segment ${i}`)
  }
  const frames = ends.map((end, i) => end - (ends[i - 1] ?? 0))
  const max = Math.max(...frames)
  if (max > 100) throw new Error(`longest frame was ${max} ms (limit 100 ms)`)
  // A window loses a frame only when its start crosses that frame.
  let worstFps = Infinity
  for (const start of [0, ...ends]) {
    if (start + 1000 > ends[ends.length - 1]!) break
    worstFps = Math.min(worstFps, ends.filter(end => start < end && end <= start + 1000).length)
  }
  if (worstFps < 30) throw new Error(`fewest frames in one second: ${worstFps} (minimum 30 frames)`)
  return { max, worstFps, reported_only: { frames: frames.length, over25: frames.filter(f => f > 25).length } }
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
