// The commits of an intent's lines, and whose each is (page.md 5.1b): the task it was linked to
// by hand, else the one its message's trailer names. Worked out here from the tasks' rows, so a
// link shows with the tasks' own read and no line is read again for it.
import { useEffect, useRef } from 'react'
import * as calls from '../api/calls'
import { Refused } from '../api/client'
import { going } from '../api/live'
import { useLive } from '../api/useLive'
import type { Commit, Line, LineCode, TaskRow } from '../api/wire'
import { taskName } from './graph'

/** A line's commits could not be read. `there`: none of its code has arrived, and what is known of that. */
export interface Unread { error: Refused; there?: LineCode }

/** What was read, by line; `items` the newest first, `more`: older ones are not in it. A line not in it is not read. */
export type Commits = ReadonlyMap<string, { items: Commit[]; more: boolean } | Unread>

export type TaskCommit = Commit & { byHand: boolean }
export interface TaskCommits { items: TaskCommit[]; more: boolean }
export type LooseCommit = Commit & { line: string }

type Owner = (c: Commit) => { task: string; byHand: boolean } | null

/** Whose a commit is among the tasks of their intent, and whether by hand; null: no task's. */
export function ownersOf(rows: readonly TaskRow[], intentNo: number): Owner {
  const linked = new Map(rows.flatMap(r => (r.linked ?? []).map(hash => [hash, r.id] as const)))
  const named = new Map(rows.map(r => [taskName(intentNo, r), r.id]))
  return c => {
    const task = linked.get(c.hash) ?? named.get(c.task ?? '')
    return task === undefined ? null : { task, byHand: linked.has(c.hash) }
  }
}

/** Every commit read, once, as the first line that has it gives it; each line's oldest first. */
function all(commits: Commits): LooseCommit[] {
  const each = [...commits].flatMap(([line, r]) => ('error' in r ? [] : r.items).map(c => ({ ...c, line })).reverse())
  const seen = new Set<string>()
  return each.filter(c => !seen.has(c.hash) && seen.add(c.hash))
}

/** A task's commits, oldest first; undefined while its line is not read. */
export function commitsOf(task: TaskRow | undefined, commits: Commits | undefined, owner: Owner): TaskCommits | Unread | undefined {
  const own = task?.line ? commits?.get(task.line) : undefined
  if (!own || 'error' in own) return own
  return { items: all(commits!).flatMap(c => (owner(c)?.task === task!.id ? [{ ...c, byHand: owner(c)!.byHand }] : [])), more: own.more }
}

/** The commits read that are no task's, but for the merges that name none: git writes their message. */
export const looseOf = (commits: Commits, owner: Owner): LooseCommit[] => all(commits).filter(c => owner(c) === null && !(c.changed?.merge && c.task === null))

/** Whether a line has commits to read: it has a branch in a repository. */
export const hasCode = (l: Line | undefined): l is Line => !!l?.repository && !!l.branch

const NONE: Commits = new Map()

/**
 * The commits of `lines`, once their tasks (`rows`) are read; again when code arrives (`code`: a
 * commit does at its turn's end, after its task's last change), when a line, its branch or its
 * base changes, and for what is said where none has arrived, with its machine (`projects`).
 */
export function useCommits(name: string, lines: Line[], rows: TaskRow[] | undefined): Commits | undefined {
  const code = lines.filter(hasCode)
  const { data, retry } = useLive<Commits>(rows && code.length > 0 ? `commits:${name}` : null, ['code', 'projects'], async life => {
    const out = new Map<string, { items: Commit[]; more: boolean } | Unread>()
    // One after another: each runs git.
    for (const { id } of code) {
      if (out.size > 0) going(life)
      try {
        const r = await calls.lineCommits(id)
        out.set(id, { items: r.commits ?? [], more: r.more_commits ?? false })
      } catch (error) {
        if (!(error instanceof Refused)) throw error
        out.set(id, { error, there: error.refusal.code === 'diff.not_arrived' ? await calls.lineCode(id) : undefined })
      }
    }
    return out
  })
  const now = code.map(l => [l.id, l.branch, l.base]).join()
  const read = useRef(now)
  useEffect(() => {
    if (read.current && read.current !== now) retry()
    read.current = now
  }, [now, retry])
  return rows && code.length === 0 ? NONE : data
}
