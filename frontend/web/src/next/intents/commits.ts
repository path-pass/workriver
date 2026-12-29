// The commits of an intent's lines, and whose each is (page.md 5.1b): the task it was linked to
// by hand, else the one its message's trailer names. Worked out here from the tasks' rows, so a
// link shows with the tasks' own read and no line is read again for it.
import { useEffect, useRef } from 'react'
import * as calls from '../api/calls'
import { Refused } from '../api/client'
import { going } from '../api/live'
import { useLive } from '../api/useLive'
import type { Commit, Line, TaskRow } from '../api/wire'
import { taskName } from './graph'

/** What was read, by line; `items` the newest first, `more`: older ones are not in it. Null: refused. A line not in it is not read. */
export type Commits = ReadonlyMap<string, { items: Commit[]; more: boolean } | null>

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
  const each = [...commits].flatMap(([line, r]) => (r?.items ?? []).map(c => ({ ...c, line })).reverse())
  const seen = new Set<string>()
  return each.filter(c => !seen.has(c.hash) && seen.add(c.hash))
}

/** A task's commits, oldest first; undefined while its line is not read, null when it cannot be. */
export function commitsOf(task: TaskRow | undefined, commits: Commits | undefined, owner: Owner): TaskCommits | null | undefined {
  const own = task?.line ? commits?.get(task.line) : undefined
  if (!own) return own
  return { items: all(commits!).flatMap(c => (owner(c)?.task === task!.id ? [{ ...c, byHand: owner(c)!.byHand }] : [])), more: own.more }
}

/** The commits read that are no task's, but for the merges that name none: git writes their message. */
export const looseOf = (commits: Commits, owner: Owner): LooseCommit[] => all(commits).filter(c => owner(c) === null && !(c.changed?.merge && c.task === null))

/** Whether a line has commits to read: it has a branch in a repository. */
export const hasCode = (l: Line | undefined): l is Line => !!l?.repository && !!l.branch

const NONE: Commits = new Map()

/**
 * The commits of `lines`, read when the view opens and again when a task of `rows` comes or
 * changes its state, or a line its branch or base: no notice says that a branch moved, and a diff is not read on any (14.3).
 */
export function useCommits(name: string, lines: Line[], rows: TaskRow[] | undefined): Commits | undefined {
  const code = lines.filter(hasCode)
  const { data, retry } = useLive<Commits>(rows && code.length > 0 ? `commits:${name}` : null, [], async life => {
    const out = new Map<string, { items: Commit[]; more: boolean } | null>()
    // One after another: each runs git on the machine that has the line.
    for (const { id } of code) {
      if (out.size > 0) going(life)
      try {
        const r = await calls.lineCommits(id)
        out.set(id, { items: r.commits ?? [], more: r.more_commits ?? false })
      } catch (e) {
        if (!(e instanceof Refused)) throw e
        out.set(id, null)
      }
    }
    return out
  })
  const now = rows && `${code.map(l => [l.id, l.branch, l.base]).join()} ${rows.map(r => r.id + r.state).join()}`
  const read = useRef(now)
  useEffect(() => {
    if (read.current !== undefined && read.current !== now) retry()
    read.current = now
  }, [now, retry])
  return rows && code.length === 0 ? NONE : data
}
