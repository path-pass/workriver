// The page's reads and the change stream between them (page.md 14.3, 21.2 rule 4):
//
// - **Per view, at most one read in flight**; notices during a read make one more read after
//   it, however many came.
// - A view reads again only when a notice's kind concerns it and its place touches the view's
//   (places.ts).
// - **A hidden tab reads nothing**; shown again, a view that a notice concerned while hidden
//   reads once, and its read goes on to the end (pages.ts).
// - **On every first event of the stream** (the first connection and each one after a loss)
//   every open view reads again: a change committed while no connection was open is read then.
// - A first event that names another page machine than the one the page was loaded under
//   means the page machine changed under the page: it reloads (page.md 11).
import { concerns, type Kind, type Notice, type ViewPlace } from './places'
import type { First } from './stream'

/**
 * A read's lifetime: ended once its view closed or the tab is hidden. A read that makes more
 * than one request (a list's pages, a lookup after a lookup) asks it before each one after the
 * first (`going`), so nothing is asked for a view that is gone or not seen.
 */
export interface Life {
  readonly ended: boolean
}

/** A read stopped because its view closed or the tab hid: it shows nothing, and owes a read. */
export class Stopped extends Error {}

/** Throws `Stopped` when `life` ended: called before each request after a read's first. */
export function going(life: Life): void {
  if (life.ended) throw new Stopped()
}

/** A life that never ends (a test's, or a read no view holds). */
export const ALWAYS: Life = { ended: false }

/** What a view reads, of which kinds, at which place. */
export interface ViewSpec {
  kinds: readonly Kind[]
  place: ViewPlace
  read(life: Life): Promise<void>
}

export interface Visibility {
  hidden(): boolean
}

/** One view's reads: never two at once, never one while hidden. */
export class Reader {
  private inFlight = false
  private again = false
  private owed = false
  private closed = false
  private readonly life: Life

  constructor(
    readonly spec: ViewSpec,
    private readonly vis: Visibility,
  ) {
    const self = this
    this.life = {
      get ended() {
        return self.closed || self.vis.hidden()
      },
    }
  }

  /** Read now, or once more after the read in flight, or once shown. */
  poke(): void {
    if (this.closed) return
    if (this.vis.hidden()) {
      this.owed = true
      return
    }
    if (this.inFlight) {
      this.again = true
      return
    }
    void this.run()
  }

  /** A notice: a read if it concerns this view. */
  notice(n: Notice): void {
    if (concerns(n, this.spec.kinds, this.spec.place)) this.poke()
  }

  /** The tab is shown again: the read it owes, if any. */
  shown(): void {
    if (!this.owed) return
    this.owed = false
    this.poke()
  }

  close(): void {
    this.closed = true
  }

  private async run() {
    this.inFlight = true
    try {
      let stopped = false
      do {
        this.again = false
        try {
          await this.spec.read(this.life)
          stopped = false
        } catch (e) {
          // A read stopped by the tab hiding is owed: shown again, it reads from the start.
          stopped = e instanceof Stopped
          /* otherwise the view shows its own failure */
        }
      } while (this.again && !this.closed && !this.vis.hidden())
      if (!this.closed && this.vis.hidden() && (this.again || stopped)) {
        this.again = false
        this.owed = true
      }
    } finally {
      this.inFlight = false
    }
  }
}

/** Whether the stream is connected, and the last change it told of. */
export interface Connection {
  /** null: not connected yet since the page loaded. */
  connected: boolean | null
  /** When the last notice came (ms), for "the time of the last change seen". */
  lastChange: number | null
}

/** The open views and the stream that feeds them. */
export class Hub {
  private readers = new Set<Reader>()
  private machine: string | null | undefined = undefined
  private listeners = new Set<() => void>()
  connection: Connection = { connected: null, lastChange: null }

  constructor(
    private readonly vis: Visibility,
    private readonly now: () => number,
    private readonly machineChanged: () => void,
  ) {}

  /** A view opens: it reads at once, and on every notice that concerns it. */
  open(spec: ViewSpec): Reader {
    const r = new Reader(spec, this.vis)
    this.readers.add(r)
    r.poke()
    return r
  }

  closeView(r: Reader): void {
    r.close()
    this.readers.delete(r)
  }

  /** The stream's first event: every open view reads again. */
  first(f: First): void {
    const m = f.page_machine ? `${f.page_machine.n}/${f.page_machine.machine}` : null
    if (this.machine !== undefined && this.machine !== m) {
      this.machineChanged()
      return
    }
    this.machine = m
    this.set({ ...this.connection, connected: true })
    // The first connection too: a commit between a view's first read and the stream's
    // registration is read now.
    for (const r of this.readers) r.poke()
  }

  notice(n: Notice): void {
    this.set({ ...this.connection, lastChange: this.now() })
    for (const r of this.readers) r.notice(n)
  }

  lost(): void {
    if (this.connection.connected === false) return
    this.set({ ...this.connection, connected: false })
  }

  /** The tab is shown again. */
  shown(): void {
    for (const r of this.readers) r.shown()
  }

  subscribe = (f: () => void): (() => void) => {
    this.listeners.add(f)
    return () => this.listeners.delete(f)
  }

  private set(c: Connection) {
    this.connection = c
    for (const f of this.listeners) f()
  }
}
