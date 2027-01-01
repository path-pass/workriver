// An output's reads (page.md 21.2 rule 4; 5.3): one request in flight each way.
//
// - **The reader's read** (the view opens, an `output` notice, the stream's first event, the tab
//   shown again): with no list, the last rows; with one, **catching up** from the forward
//   position held, page after page, until a page has no `newer`.
// - **Up**: one page back from `older`, when the list draws a row near its top.
//
// An answer is for the list shown when it was asked (`Gen`): an answer of another is neither
// used nor clears anything. A failure ends its list: a position no longer taken reads the last
// rows again; any other shows its frame, and the next read starts again. No answer: what is
// shown stays, and the reader's read is made again (live.ts); a page up is asked again by the
// scroll. A closed view's reads end.
import { Refused, SignedOut, Unreachable } from '../../api/client'
import type { OutputWay } from '../../api/calls'
import { going, type Life } from '../../api/live'
import type { OutputPage } from '../../api/wire'
import { after, before, forward, rowKey, start, type Held } from './held'

export interface Deps {
  read(way: OutputWay): Promise<OutputPage>
  /** Asks for the reader's read (once more, after the one in flight). */
  again(): void
}

class Gen {
  held: Held | undefined
  up?: Promise<void>
}

export class OutputReads {
  private gen: Gen | null = new Gen()
  /** A list stands on the screen: the one shown, or the one before it while it is read anew. */
  private stands = false

  constructor(
    private readonly deps: Deps,
    /** What to show: the list, or a failure. */
    private readonly shown: (held: Held | undefined, error?: unknown) => void,
  ) {}

  /** The reader's read: the last rows, or catching up. */
  async read(life: Life): Promise<void> {
    if (this.gen === null) return
    const g = this.gen
    if (g.held === undefined) {
      let more = false
      await this.ask(g, {}, p => {
        this.set(g, start(p))
        more = p.newer !== undefined
      })
      if (!more) return
    }
    for (let first = true, more = true; more; first = false) {
      if (!first) going(life)
      more = false
      if (g !== this.gen || g.held === undefined) return
      await this.ask(g, { after: forward(g.held) }, p => {
        this.set(g, after(g.held!, p))
        more = p.newer !== undefined
      })
    }
  }

  /** One page back from the top of the list that starts at `first`, when there is one and none is on its way. */
  async older(first: string): Promise<void> {
    const g = this.gen
    const h = g?.held
    if (g == null || h?.older === undefined || g.up || !h.items[0] || rowKey(h.items[0]) !== first) return
    g.up = this.ask(g, { before: h.older }, p => this.set(g, before(g.held!, p)))
    try {
      await g.up
    } catch (e) {
      if (!(e instanceof Unreachable)) throw e
    } finally {
      g.up = undefined
    }
  }

  /** The view closed: nothing on its way is used, and nothing more is read. */
  close(): void {
    this.gen = null
  }

  private async ask(g: Gen, way: OutputWay, use: (p: OutputPage) => void): Promise<void> {
    let p: OutputPage
    try {
      p = await this.deps.read(way)
    } catch (e) {
      if (g !== this.gen) return
      if (!this.failed(e)) throw e
      return
    }
    // An older snapshot already on its way may lack these late rows.
    // Let it extend the loaded range before filtering the forward reply.
    if ('after' in way && g.up) await g.up.catch(() => {})
    if (g === this.gen) use(p)
  }

  private set(g: Gen, h: Held): void {
    g.held = h
    this.stands = true
    this.shown(h)
  }

  private failed(e: unknown): boolean {
    if (e instanceof SignedOut) return true
    if (e instanceof Unreachable) {
      if (!this.stands) this.shown(undefined, e)
      return false
    }
    if (!(e instanceof Refused)) return false
    this.gen = new Gen()
    if (e.refusal.code === 'position.invalid') this.deps.again()
    else {
      this.stands = false
      this.shown(undefined, e)
    }
    return true
  }
}
