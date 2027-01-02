// The commits of an intent's lines, and whose each is (page.md 5.1b): the task it was linked to
// by hand, else the one its message's trailer names. Worked out here from the tasks' rows, so a
// link shows with the tasks' own read and no line is read again for it.
import { useEffect, useRef } from 'react'
import * as calls from '../api/calls'
import { Refused } from '../api/client'
import { going } from '../api/live'
import { useLive } from '../api/useLive'
import type { Commit, Line, LineCode, LineDiff, TaskRow } from '../api/wire'
import { taskName } from './graph'

/** A line's commits could not be read. `there`: none of its code has arrived, and what is known of that. */
export interface Unread { error: Refused; there?: LineCode }

/** What was read of a line: `items` the newest first, `more`: older ones are not in it; `to`, `pair`: the newest, and which copy it was. */
type Listed = { items: Commit[]; more: boolean } & Partial<Pick<LineDiff, 'to' | 'pair'>>

/** What was read, by line. A line not in it is not read. */
export type Commits = ReadonlyMap<string, Listed | Unread>

/**
 * A line's commits where they can be claimed to be its own as it is now: not when they could not be read, when
 * the copy there is (`code`) is another than the one read, or is of a branch or a base the line had before.
 */
export const copyOf = (read: Listed | Unread | undefined, code: LineCode | undefined): Listed | undefined =>
  read && !('error' in read) && code?.copy.state === 'held' && code.copy.current && code.copy.pair === read.pair ? read : undefined

export type TaskCommit = Commit & { byHand: boolean }
export interface TaskCommits { items: TaskCommit[]; more: boolean }
/** `quiet`: no gap to close yet, as no task of its line was handed in, or one is under way. */
export type LooseCommit = Commit & { line: string; quiet: boolean }
/** `without`: the lines read that do not have it, or could not be read. */
type Read = Commit & { line: string; without: ReadonlySet<string> }

type Owner = (c: Commit & Partial<Pick<Read, 'without'>>) => { task: string; byHand: boolean } | null

/**
 * Whose a commit is among the tasks of their intent, and whether by hand; null: no task's. A link
 * is recorded before its commit arrived too, unchecked: it counts only where the task's line has it.
 */
export function ownersOf(rows: readonly TaskRow[], intentNo: number): Owner {
  const linked = new Map(rows.flatMap(r => (r.linked ?? []).map(hash => [hash, r] as const)))
  const named = new Map(rows.map(r => [taskName(intentNo, r), r.id]))
  return c => {
    const by = linked.get(c.hash)
    if (by && !c.without?.has(by.line ?? '')) return { task: by.id, byHand: true }
    const task = named.get(c.task ?? '')
    return task === undefined ? null : { task, byHand: false }
  }
}

/** Every commit read, once, as the first line that has it gives it; each line's oldest first. */
function all(commits: Commits): Read[] {
  const found = new Map<string, Read & { without: Set<string> }>()
  for (const [line, r] of commits) {
    for (const c of 'error' in r ? [] : [...r.items].reverse()) {
      if (!found.has(c.hash)) found.set(c.hash, { ...c, line, without: new Set(commits.keys()) })
      found.get(c.hash)!.without.delete(line)
    }
  }
  return [...found.values()]
}

/** A task's commits, oldest first; undefined while its line is not read. */
export function commitsOf(task: TaskRow | undefined, commits: Commits | undefined, owner: Owner): TaskCommits | Unread | undefined {
  const own = task && commits?.get(task.line)
  if (!own || 'error' in own) return own
  return { items: all(commits!).flatMap(c => (owner(c)?.task === task!.id ? [{ ...c, byHand: owner(c)!.byHand }] : [])), more: own.more }
}

/** The commits read that are no task's among `tasks`, the intent's, but for the merges that name none: git writes their message. */
export function looseOf(commits: Commits, owner: Owner, tasks: readonly TaskRow[]): LooseCommit[] {
  // A review and a gate hand in no commits.
  const lines = (state: TaskRow['state']) => new Set(tasks.filter(t => t.state === state && t.kind !== 'review' && t.kind !== 'gate').map(t => t.line))
  const [handedIn, doing] = [lines('delivered'), lines('doing')]
  return all(commits).filter(c => owner(c) === null && !(c.changed?.merge && c.task === null)).map(c => ({ ...c, quiet: !handedIn.has(c.line) || doing.has(c.line) }))
}

const NONE: Commits = new Map()

/**
 * The commits of `lines`, once their tasks (`rows`) are read; again when code arrives (`code`: a
 * commit does at its turn's end, after its task's last change), when a line, its branch or its
 * base changes, and for what is said where none has arrived, with its machine (`projects`).
 */
export function useCommits(name: string, lines: Line[], rows: TaskRow[] | undefined): Commits | undefined {
  const { data, retry } = useLive<Commits>(rows && lines.length > 0 ? `commits:${name}` : null, ['code', 'projects'], async life => {
    const out = new Map<string, Listed | Unread>()
    // One after another: each runs git.
    for (const { id } of lines) {
      if (out.size > 0) going(life)
      try {
        const r = await calls.lineCommits(id)
        out.set(id, { items: r.commits ?? [], more: r.more_commits ?? false, to: r.to, pair: r.pair })
      } catch (error) {
        if (!(error instanceof Refused)) throw error
        out.set(id, { error, there: error.refusal.code === 'diff.not_arrived' ? await calls.lineCode(id) : undefined })
      }
    }
    return out
  })
  const now = lines.map(l => [l.id, l.branch, l.base]).join()
  const read = useRef(now)
  useEffect(() => {
    if (read.current && read.current !== now) retry()
    read.current = now
  }, [now, retry])
  return rows && lines.length === 0 ? NONE : data
}
