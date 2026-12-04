// Where each part of the left column comes from (page.md 4, 14.1). **One place decides each
// source**, so that when an answer carries a part its page reads it from there and nothing
// else changes.
//
// A part the column needs that no answer has yet is marked `absent-part:` with the response
// that should carry it and its R-row: it is drawn when that response carries it (rule 1: an
// addition not there is absent, never made up, and never one read per row to make it up).
import * as calls from '../api/calls'
import type { Agent, Intent, IntentParts, Machine, Project } from '../api/types'

/** Level one: the open projects, each with what its row draws. */
export interface ProjectRow {
  project: Project
  /** The project's manager on its line; null: none is live. Undefined: not read. */
  manager: Agent | null | undefined
  // absent-part: the count of intents under way, "进行中的 intent N" (GET /api/projects, R1; page.md 14.1, 19 item 11)
  underWay?: number
  // absent-part: the needs-you number over the project and all its intents (GET /api/projects, R1; A3b)
  needs?: number
}

/**
 * Level one's rows. The manager's line is read per project from its live agents (R12) until
 * GET /api/projects carries it: allowed because projects are few and it is one read per
 * project on screen, re-read by its place's notice, never on a timer (the manager's answer in
 * P1).
 */
export async function projectRows(): Promise<{ rows: ProjectRow[]; archived?: number }> {
  const all = await calls.projects()
  // absent-part: the manager's line of each project (GET /api/projects, R1 with R12; page.md 14.1): until then, one GET /api/agents?project=&state=live per project
  const managers = await Promise.all(all.map(p => managerOf(p.id)))
  // absent-part: the count of archived projects, "archived (N)" (GET /api/projects, R1; page.md 14.1)
  return { rows: all.map((project, k) => ({ project, manager: managers[k] })) }
}

/** The project's manager on this or any machine: the live one, or none. */
export async function managerOf(project: string): Promise<Agent | null> {
  const live = await calls.liveAgents(project)
  return live.find(a => a.role === 'manager' && a.intent === null) ?? null
}

/** Level two: one project, its manager, its intents under way, and the machines' names. */
export interface ProjectLevel {
  project: Project
  manager: Agent | null
  intents: Intent[]
  machines: Machine[]
  /** This machine (the one that serves the page). */
  here: string
  // absent-part: the ended count, "已结束 (N)" (GET /api/projects/{id}/sidebar, R1; page.md 14.1)
  ended?: number
  // absent-part: the other projects' needs-you number beside "← 所有项目" (GET /api/projects/{id}/sidebar, R1; A3b)
  othersNeed?: number
}

export async function projectLevel(id: string): Promise<ProjectLevel> {
  const [{ project }, manager, intents, m] = await Promise.all([calls.project(id), managerOf(id), calls.sidebar(id), calls.machines()])
  return { project, manager, intents, machines: m.items, here: m.this }
}

/** The intent picked on the left: its team, and its teamlead's line (read for this one only). */
export interface PickedIntent {
  parts: IntentParts
  lead: Agent | null
}

export async function pickedIntent(id: string): Promise<PickedIntent> {
  const parts = await calls.intent(id)
  const leadId = parts.team?.lead ?? null
  const lead = leadId ? await calls.agent(leadId).catch(() => null) : null
  return { parts, lead }
}

// absent-part: an intent row's state in README 5.2's words, its team's and teamlead's state and its machine's connection (GET /api/projects/{id}/sidebar, R1 with R5, R12 and R3; page.md 14.1)
// absent-part: an intent row's needs-you number (GET /api/projects/{id}/sidebar, R1; A3b)
// absent-part: an intent's size, S/M/L (the sidebar and every intent read, R1 and R4; A6)
// absent-part: a machine's trouble, "机器 · 1 台离线" (GET /api/machines, R3: connection and version; N5)
// absent-part: tasks by name in go to, `i14#5` (GET /api/names, R4/R7; A3b)
