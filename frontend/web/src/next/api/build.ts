// One build (docs/design/next/wire.md 3): what the service owns is a closed type only if the
// page never meets a service of another build. The page's id is compiled in (vite.config.ts);
// the service names its own on every API answer (`x-workriver-build`) and in the change
// stream's first event. On a difference the page loads the document again before it hands
// anything on. A page that is no build (`vite serve`: `dev`) compares nothing.

declare const __WORKRIVER_BUILD__: string

/** This page's build. */
export const BUILD: string = __WORKRIVER_BUILD__

/** The header that names the service's build. */
export const BUILD_HEADER = 'x-workriver-build'

/** Whether an answer naming `theirs` comes from another build than the page's `mine`. */
export function otherBuild(mine: string, theirs: string | null | undefined): boolean {
  return mine !== 'dev' && typeof theirs === 'string' && theirs !== mine
}

/** A promise that never settles: what a read answers while the document loads again. */
export function never<T>(): Promise<T> {
  return new Promise<T>(() => {})
}
