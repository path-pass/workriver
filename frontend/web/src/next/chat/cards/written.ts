// What a card draws after its own write (page.md 8.2, 8.3; W26, W27). The POST answers with
// the record as it is now (the gate's task, the request with its new answer): the card draws
// that, and its controls stay off, until the record it was drawn from changes (the
// conversation's next read). A read from before the write, the same record, changes nothing;
// so the controls do not come back between the POST's answer and that read, where a second
// click would write a second answer. A write whose record could not be read after keeps the
// record drawn, its controls off, the same way.
import { useState } from 'react'

export interface Written<T> {
  /** The record to draw: the write's own answer while the one drawn from is unchanged. */
  shown: T
  /** A write came back and the record drawn from has not changed since: no second one. */
  wrote: boolean
  /** The write came back: with the record as it is now, or null when it was not read. */
  took(after: T | null): void
}

export function useWritten<T>(drawn: T): Written<T> {
  const now = JSON.stringify(drawn)
  const [after, setAfter] = useState<{ from: string; value: T } | null>(null)
  const held = after !== null && after.from === now
  return { shown: held ? after.value : drawn, wrote: held, took: v => setAfter({ from: now, value: v ?? drawn }) }
}
