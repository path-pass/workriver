// What the page holds of a project's rules (page.md 4): what the user has written for a
// text and not saved, kept while the page is open as a gate's form keeps its own, and the way to
// the window that shows the three.
import { createContext, useContext, useEffect } from 'react'
import type { Audience, ProjectRules, RulesIn } from '../api/wire'

/** `on`: the version it was started from. An emptied text is one too. */
export type RulesDraft = Pick<RulesIn, 'on' | 'text'> & {
  /** What the save on its way has sent, also in a window opened again: until it ends, no edit is taken for none. */
  saving?: object
}

/** By project and audience (`rulesKey`). */
export type RulesDrafts = Map<string, RulesDraft>

export const rulesKey = (project: string, audience: Audience) => `${project}/${audience}`

/** The page's one read of a project's rules, and its one window on them (RulesWindow.tsx). */
export interface RulesPlace {
  /** Opens the window of `project`, on the tab of `audience`. */
  open(project: string, audience?: Audience): void
  /** Has the rules of `project` read until the answer is called. */
  ask(project: string): () => void
  project: string | null
  /** Those of `project`, once read. */
  rules: ProjectRules | undefined
}

export const RulesContext = createContext<RulesPlace>({ open: () => {}, ask: () => () => {}, project: null, rules: undefined })

/** Whether suggestion `id` still waits for the user. */
export function useWaits(project: string, id: string): boolean {
  const { ask, project: of, rules } = useContext(RulesContext)
  useEffect(() => ask(project), [ask, project])
  return of === project && rules !== undefined && rules.items.some(r => r.suggestion?.id === id)
}
