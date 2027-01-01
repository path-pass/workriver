// The one way the page acts (page.md 10, 11): every write of the user goes through a runner
// that runs **one at a time** (a second press while one is on its way sends nothing) and keeps
// **its refusal to show in place**, with the API's code for "copy details" (app/frames.tsx
// RefusalLine). A control is disabled while its runner is busy.
import { useEffect, useRef, useState } from 'react'
import { SignedOut } from './client'

/** One control's (or one row's) writes, one at a time, with the last refusal. */
export class OneAtATime {
  busy = false
  error: unknown = null

  /** `changed` is told when `busy` or `error` changes. */
  constructor(protected readonly changed: () => void) {}

  /**
   * Runs `f` unless a run is on its way (then nothing is sent: null). The answer, or null when
   * it was refused: the refusal is `error` until the next run.
   */
  async run<T>(f: () => Promise<T>): Promise<{ value: T } | null> {
    if (this.busy) return null
    this.busy = true
    this.error = null
    this.changed()
    try {
      return { value: await f() }
    } catch (e) {
      // A refused session is on its way to the sign-in page: nothing to show here.
      if (!(e instanceof SignedOut)) this.error = e
      return null
    } finally {
      this.busy = false
      this.changed()
    }
  }

  /** The refusal is no longer shown (its dialog closed). */
  clear(): void {
    if (this.error === null) return
    this.error = null
    this.changed()
  }
}

/** A runner for a component: it re-renders on a change, and not after it is gone. */
export function useAct(): OneAtATime {
  const [, bump] = useState(0)
  const alive = useRef(true)
  const ref = useRef<OneAtATime | null>(null)
  ref.current ??= new OneAtATime(() => {
    if (alive.current) bump(n => n + 1)
  })
  useEffect(() => {
    alive.current = true
    return () => {
      alive.current = false
    }
  }, [])
  return ref.current
}
