// The page's reads and the change stream between them (page.md 14.3, 21.2 rule 4):
//
// - **Per view, at most one read every 0.2 s (`READ_EVERY_MS`), the first at once, and never two
//   at once**: notices while a read is in flight or within the interval make one read after
//   both, however many came.
// - A view reads again when a notice names a kind it reads (stream.ts): a notice says nothing of
//   where (services.md 4.3, U21). A view may also hear each such notice as it comes (`heard`).
// - **A hidden tab reads nothing**; shown again, a view a notice was for while hidden
//   reads once, and its read goes on to the end (pages.ts). The one exception (page.md
//   14.3): a view whose `whileHidden` says so reads as if shown, "needs you" while the sound
//   or the notification is on.
// - **On every first event of the stream** (the first connection and each one after a loss)
//   every open view reads again: a change committed while no connection was open is read then.
import type { Kind, Notice } from './stream'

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

/** What a view reads, and of which kinds. */
export interface ViewSpec {
  kinds: readonly Kind[]
  read(life: Life): Promise<void>
  /** Read in a hidden tab too, while this says so (page.md 14.3's one exception). */
  whileHidden?: () => boolean
  /** Each notice of its kinds, as it comes (not the stream's first event, which is none). */
  heard?: (n: Notice) => void
}

export interface Visibility {
  hidden(): boolean
}

/** The least time between the starts of two reads of one view (services.md 4.3, page.md 14.3). */
export const READ_EVERY_MS = 200

/**
 * One view's reads: at most one every `READ_EVERY_MS`, the first at once; never two at once;
 * never one while hidden. A read asked for while one is in flight or before the interval has
 * passed is one pending read, made when both are over: however many notices came, nothing is
 * dropped and nothing queues.
 */
export class Reader {
  private inFlight = false
  /** The interval since the last read started has not passed yet. */
  private waiting: ReturnType<typeof setTimeout> | null = null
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
        return self.closed || self.hidden()
      },
    }
  }

  /** Hidden for this view: the tab is, and the view does not read while it is. */
  private hidden(): boolean {
    return this.vis.hidden() && this.spec.whileHidden?.() !== true
  }

  /** Read now, or once when the read in flight and the interval are over, or once shown. */
  poke(): void {
    if (this.closed) return
    if (this.hidden()) {
      this.owed = true
      return
    }
    this.again = true
    this.next()
  }

  /** A notice: a read if it names a kind this view reads. */
  notice(n: Notice): void {
    if (!n.kinds.some(k => (this.spec.kinds as readonly string[]).includes(k))) return
    this.spec.heard?.(n)
    this.poke()
  }

  /** The tab is shown again: the read it owes, if any. */
  shown(): void {
    if (!this.owed) return
    this.owed = false
    this.poke()
  }

  close(): void {
    this.closed = true
    if (this.waiting !== null) clearTimeout(this.waiting)
    this.waiting = null
  }

  /** The pending read, if nothing holds it back; a hidden tab owes it instead. */
  private next() {
    if (this.closed || !this.again || this.inFlight || this.waiting !== null) return
    this.again = false
    if (this.hidden()) {
      this.owed = true
      return
    }
    void this.run()
  }

  private async run() {
    this.inFlight = true
    this.waiting = setTimeout(() => {
      this.waiting = null
      this.next()
    }, READ_EVERY_MS)
    try {
      await this.spec.read(this.life)
    } catch (e) {
      // A read stopped by the tab hiding is owed: shown again, it reads from the start.
      if (e instanceof Stopped && !this.closed) this.owed = true
      /* otherwise the view shows its own failure */
    } finally {
      this.inFlight = false
    }
    this.next()
  }
}

/** Whether the stream is connected, and the last change it told of. */
export interface Connection {
  /** null: not connected yet since the page loaded. */
  connected: boolean | null
  /** When the last notice came (ms): the last update received, not when the stream was lost. */
  lastChange: number | null
}

/** The open views and the stream that feeds them. */
export class Live {
  private readers = new Set<Reader>()
  private listeners = new Set<() => void>()
  connection: Connection = { connected: null, lastChange: null }

  constructor(
    private readonly vis: Visibility,
    private readonly now: () => number,
  ) {}

  /** A view opens: it reads at once, and on every notice of a kind it reads. */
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
  first(): void {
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
