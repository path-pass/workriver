// The open projects with their numbers (page.md 4, 14.1): `GET /api/projects`, read once for the
// page (`SharedProjects`, App.tsx) and taken by level one, the footer's sign-in words and the
// narrow bar's sum (lesson: a shared read is read once). Its needs-you numbers count gates
// (`work`), requests (`inputs`), unread messages (`chat`) and expired sign-ins (`agents`), so a
// notice of any of these, or of `projects`, reads it again (14.3: a view names every kind it draws).
import { createContext, useContext } from 'react'
import * as calls from '../api/calls'
import type { ListedProject } from '../api/types'
import { useLive } from '../api/useLive'

export const PROJECTS_KINDS = ['projects', 'work', 'inputs', 'chat', 'agents'] as const

export interface Projects {
  /** Undefined until a read answers. */
  data: { items: ListedProject[]; signed_out_machines: number } | undefined
  /** The read failed, with nothing read before it to show. */
  error: unknown
  retry(): void
}

export const SharedProjects = createContext<Projects | null>(null)

/** The page's one read of them (App.tsx). */
export function useProjectsRead(): Projects {
  const live = useLive('projects', PROJECTS_KINDS, () => calls.projects())
  return { data: live.data, error: live.error, retry: live.retry }
}

/** The page's read: the page is put together in app/, which provides it. */
export function useProjects(): Projects {
  const shared = useContext(SharedProjects)
  if (shared === null) throw new Error('no SharedProjects: the page is put together in app/')
  return shared
}

/** The needs-you number over every open project (the narrow bar's "projects"); undefined until read. */
export function needsOverAll(p: Projects): number | undefined {
  return p.data?.items.reduce((n, x) => n + x.needs, 0)
}
