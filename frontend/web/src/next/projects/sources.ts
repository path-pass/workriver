// Where each part of the left column comes from (page.md 4, 14.1). **One place decides each
// source**, so that when an answer carries a part its page reads it from there and nothing
// else changes.
//
// A part the column needs that no answer has yet is marked `absent-part:` with the response
// that should carry it and its R-row: it is drawn when that response carries it (rule 1: an
// addition not there is absent, never made up, and never one read per row to make it up).
import * as calls from '../api/calls'
import { together } from '../api/client'
import { going, type Life } from '../api/live'
import type { Agent, Intent, IntentLine, Machine, Project } from '../api/wire'

/** Level one: the open projects, each with what its row draws. */
export interface ProjectRow {
  project: Project
  /** The project's manager on its line: its role's row, running or closed (GET /api/projects, R1 with R12). */
  manager: Agent
  /** Its intents under way, "进行中的 intent N" (GET /api/projects, R1). */
  underWay?: number
  /** The needs-you number over the project and all its intents (GET /api/projects, R1). */
  needs?: number
}

// absent-part: the count of archived projects, "archived (N)" (GET /api/projects, R1; page.md 14.1)

/** Level two: one project, its manager, its intents under way, and the machines' names. */
export interface ProjectLevel {
  /** When this read began, by the page's count ([tick]). */
  began: number
  project: Project
  manager: Agent
  intents: IntentLine[]
  machines: Machine[]
  /** The ended count, "已结束 (N)" (GET /api/projects/{id}/sidebar, R1). */
  ended?: number
  /** The other projects' needs-you number beside "← 所有项目" (GET /api/projects/{id}/sidebar, R1). */
  othersNeed?: number
}

/**
 * The page's count of its reads of a project, each as it begins, and of its saves in one, each as it is
 * answered: what the one with the higher number says is the newer.
 */
let count = 0
export const tick = () => ++count

export async function projectLevel(id: string): Promise<ProjectLevel> {
  const began = tick()
  const [{ project, manager }, side, m] = await together([calls.project(id), calls.sidebar(id), calls.machines()])
  return { began, project, manager, intents: side.items, ended: side.ended, othersNeed: side.others_need, machines: m.items }
}

/** Only the picked row reads its teamlead for the chip. */
export async function pickedIntent(id: string, life: Life): Promise<Agent | null> {
  const { team } = await calls.intent(id)
  if (!team?.lead) return null
  going(life)
  return calls.agent(team.lead)
}

/** How far a chain of attempts is followed: an intent superseded more times than this is not. */
export const ATTEMPTS = 16

/**
 * The present attempt of an earlier one (page.md 3.3): the end of the chain of intents that
 * supersede it, one after another, the ended ones included. Backward from the intents under
 * way, then forward through the ended ones, each bounded. None when no attempt supersedes it.
 */
export async function presentAttempt(earlier: Intent, life: Life): Promise<Intent | undefined> {
  const under = (await calls.sidebar(earlier.project)).items
  const direct = under.find(i => i.supersedes === earlier.id)
  if (direct) return direct
  // Under way, two or more attempts on: its chain back reaches `earlier`.
  const known = new Map<string, string | null>()
  for (const p of under) {
    let at = p.supersedes
    for (let k = 0; at && k < ATTEMPTS; k++) {
      if (at === earlier.id) return p
      if (!known.has(at)) {
        going(life)
        known.set(at, (await calls.intent(at)).intent.supersedes)
      }
      at = known.get(at) ?? null
    }
  }
  // Every attempt after it ended too: forward through the ended ones.
  const next = new Map<string, Intent>()
  going(life)
  for (const i of await calls.endedIntents(earlier.project)) if (i.supersedes) next.set(i.supersedes, i)
  let present: Intent | undefined
  for (let at = next.get(earlier.id), k = 0; at && k < ATTEMPTS; at = next.get(at.id), k++) present = at
  return present
}

// absent-part: tasks by name in go to, `i14#5` (GET /api/names, R4/R7; A3b)
