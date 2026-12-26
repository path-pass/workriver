// The open conversation's input box, as another part of the page reaches it (page.md 5.2, 7.1):
// the Composer that is drawn registers how a text is added to it, and "add to message" in the
// code view adds through it. With no conversation open there is none, and only "copy" is shown.
import { createContext, useContext, useSyncExternalStore } from 'react'

export type Add = (text: string) => void

export class OpenBox {
  private add: Add | null = null
  private readonly told = new Set<() => void>()
  /** The thread that opens by itself while the user is in the box: its box takes the focus when it is drawn. */
  goesOn: string | null = null

  /** The box now drawn gives its way in; the function returned takes it away again. */
  open(add: Add) {
    this.add = add
    this.tell()
    return () => {
      if (this.add !== add) return
      this.add = null
      this.tell()
    }
  }

  readonly now = () => this.add
  readonly subscribe = (f: () => void) => {
    this.told.add(f)
    return () => void this.told.delete(f)
  }

  private tell() {
    for (const f of this.told) f()
  }
}

/** The page's one open box (a test gives its own). */
export const OpenBoxContext = createContext(new OpenBox())

/** How a text is added to the open box, or null when no box is open. */
export function useOpenBox(): Add | null {
  const box = useContext(OpenBoxContext)
  return useSyncExternalStore(box.subscribe, box.now)
}

/** `text` with `added` after it: a blank line between them when the box has text already. */
export const appended = (text: string, added: string) => (text.trim() === '' ? added : `${text.replace(/\s+$/, '')}\n\n${added}`)
