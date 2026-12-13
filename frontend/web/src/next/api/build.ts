// One build (docs/design/next/wire.md 3): what the service owns is a closed type only if the
// page never meets a service of another build. The page's id is compiled in (vite.config.ts);
// the service names its own on every API answer (`x-workriver-build`) and in the change
// stream's first event. On a difference the page stops: it hands that answer and every later
// one to no one, sends nothing more, opens no stream, keeps what is on screen, and shows one
// line with a reload control (app/Connection.tsx). It never loads itself again: that is the
// user's act, so nothing unsent is lost behind their back and nothing loops. A page that is
// no build (`vite serve`: `dev`) compares nothing.

declare const __WORKRIVER_BUILD__: string

/** This page's build. */
export const BUILD: string = __WORKRIVER_BUILD__

/** The header that names the service's build. */
export const BUILD_HEADER = 'x-workriver-build'

/** Whether an answer naming `theirs` comes from another build than the page's `mine`. */
export function otherBuild(mine: string, theirs: string | null | undefined): boolean {
  return mine !== 'dev' && typeof theirs === 'string' && theirs !== mine
}

/** Whether the page has stopped, having met a service of another build: once, for good. */
export class Stop {
  private done = false
  private readonly told = new Set<() => void>()

  get stopped(): boolean {
    return this.done
  }

  /** Stops the page; those listening are told once. */
  stop(): void {
    if (this.done) return
    this.done = true
    for (const f of [...this.told]) f()
  }

  /** `f` is called when the page stops; the returned function stops listening. */
  subscribe = (f: () => void): (() => void) => {
    this.told.add(f)
    return () => this.told.delete(f)
  }

  /** Whether an answer naming `theirs` is of another build than `mine`: if so the page stops. */
  met(mine: string, theirs: string | null | undefined): boolean {
    if (otherBuild(mine, theirs)) this.stop()
    return this.done
  }
}

/** The document's one stop. */
export const STOP = new Stop()

/** A promise that never settles: what a request answers once the page has stopped. */
export function never<T>(): Promise<T> {
  return new Promise<T>(() => {})
}
