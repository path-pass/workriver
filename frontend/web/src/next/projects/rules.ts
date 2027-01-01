// What the page holds of a project's rules (page.md 4), while it is open: what the user writes for
// each text, with its save, and the way to the window that shows the three.
import { createContext, useContext, useEffect, useReducer, useState } from 'react'
import { OneAtATime } from '../api/act'
import * as calls from '../api/calls'
import { notRead, Refused, type Receipt } from '../api/client'
import type { Audience, ProjectRules, Rules, RulesIn } from '../api/wire'

/** `on`: the version it was started from. An emptied text is one too. */
type RulesDraft = Pick<RulesIn, 'on' | 'text'>

/** Whether a save was refused because another version is in force. */
export const older = (e: unknown) => e instanceof Refused && e.refusal.code === 'projects.rules_changed'

/** What is written for one text and not saved, and its save: one at a time, whichever window began it. */
export class Writing extends OneAtATime {
  draft: RulesDraft | null = null

  write(draft: RulesDraft | null) {
    this.draft = draft
    // A refusal is of what was written.
    if (!draft) this.error = null
    this.changed()
  }

  /**
   * Keeps `draft`, unless it is the text in force again; while a save is on its way, that is not
   * known. `over`: the version a save of it takes the place of.
   */
  keep(draft: RulesDraft, over: number, inForce: Rules | null) {
    this.write(!this.busy && over === inForce?.version && draft.text === inForce.text ? null : draft)
  }

  /** Saves it in the place of version `over`; what is written meanwhile stays. `now`: the text in force, as the page has it. */
  async save(project: string, over: number, now: Rules): Promise<Receipt<ProjectRules> | null> {
    const sent = this.draft
    if (!sent) return null
    const done = await this.run(() => calls.saveRules(project, { audience: now.audience, on: over, text: sent.text }))
    const { text } = this.draft ?? sent
    if (!done) {
      // Refused for another reason than its version, it left the text in force as it was.
      this.keep({ on: sent.on, text }, over, this.error instanceof Refused && !older(this.error) ? now : null)
      return null
    }
    if (text === sent.text) this.write(null)
    else {
      // Read back after the write, it can be a later one of another window, which was not shown here.
      const after = notRead(done.value) ? null : done.value.items.find(r => r.audience === now.audience)!
      const on = after?.text === sent.text.trimEnd() ? after.version : sent.on
      this.keep({ on, text }, on, after)
    }
    return done.value
  }
}

/** What is written in the page, by project and audience. */
export function useWritings(): (project: string, audience: Audience) => Writing {
  const [, redraw] = useReducer((n: number) => n + 1, 0)
  const [held] = useState(() => new Map<string, Writing>())
  return (project, audience) => {
    const key = `${project}/${audience}`
    if (!held.has(key)) held.set(key, new Writing(redraw))
    return held.get(key)!
  }
}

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
