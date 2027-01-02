// What the user has written for a gate and not sent. Of the present page's work/drafts.ts.
import { createContext, useContext, useState, type ReactElement } from 'react'
import type { GateResult } from '../../api/wire'
import type { Local } from '../../attachments/bytes'
import { written } from '../../chat/compose'

export type GateDraft = {
  /** None until the user picks one, in a merge gate; every other gate opens with one picked. */
  result?: GateResult
  /** The option picked, whether or not it is what is answered with. */
  picked?: string
  note?: string
  files: Local[]
}

/** Whether the user put anything in. */
export const wrote = (d: GateDraft | undefined) => d !== undefined && (d.result !== undefined || d.files.length > 0 || written(d.note) !== '')

export type GateDrafts = Map<string, GateDraft>

/** Drafts live for the page, by task, even when the panel closes (answers.ts). */
export const GateDraftsContext = createContext<GateDrafts | null>(null)

export function useGateDraft(task: string) {
  const store = useContext(GateDraftsContext)!
  // Each key has one editor. Only that editor needs to render when it writes.
  const [, refresh] = useState(0)
  const save = (next: GateDraft, render = true) => {
    store.set(task, next)
    if (render) refresh(n => n + 1)
  }
  return [store.get(task), save, () => store.get(task)] as const
}

/** Read and write a saved draft without rendering the enclosing form on each keystroke. */
export function DraftText({ read, save, children }: {
  read: () => string
  save: (next: string) => void
  children: (text: string, onText: (next: string) => void) => ReactElement
}) {
  const [, refresh] = useState(0)
  return children(read(), next => { save(next); refresh(n => n + 1) })
}
