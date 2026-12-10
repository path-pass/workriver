// An output's reads (page.md 21.2 rule 4; 5.3): one request in flight each way.
//
// - **The reader's read** (the view opens, an `output` notice, the stream's first event, the tab
//   shown again): with no list, the last rows; with one, **catching up** from the forward
//   position held, page after page, until a page has no `newer`.
// - **Up**: one page back from `older`, when the list draws a row near its top.
//
// An answer is for the list shown when it was asked (`Gen`): an answer of another is neither
// used nor clears anything. A page of another file (`file_changed`) makes the list anew, a new
// `Gen`: what was asked of the list before is dropped, a page or a failure. A failure ends its list: a position no longer taken reads the last
// rows again; any other shows its frame, and the next read starts again. The service
// unreachable: what is shown stays. A closed view's reads end.
import { Refused, SignedOut, Unreachable } from '../../api/client'
import type { OutputWay } from '../../api/calls'
import { going, type Life } from '../../api/live'
import type { OutputPage } from '../../api/types'
import { after, before, forward, start, type Held } from './held'

export interface Deps {
  read(way: OutputWay): Promise<OutputPage>
  /** Asks for the reader's read (once more, after the one in flight). */
  again(): void
}

class Gen {
  held: Held | undefined
  up = false
  constructor(readonly n: number) {}
}

export class OutputReads {
  private gen: Gen | null = new Gen(0)

  constructor(
    private readonly deps: Deps,
    /** What to show: the list, or a failure. */
    private readonly shown: (held: Held | undefined, error?: unknown) => void,
  ) {}

  /** The reader's read: the last rows, or catching up. */
  async read(life: Life): Promise<void> {
    if (this.gen === null) return
    let g: Gen = this.gen
    if (g.held === undefined) {
      // A first page that is not the end (none from the end is; a new file's may be) goes on.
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
        // A page of another file goes on from the list it made.
        g = this.set(g, after(g.held!, p))
        more = p.newer !== undefined
      })
    }
  }

  /** One page back from the top of the list that starts at `first`, when there is one and none is on its way. */
  async older(first: number): Promise<void> {
    const g = this.gen
    const h = g?.held
    if (g == null || h?.older === undefined || g.up || h.items[0]?.seq !== first) return
    g.up = true
    await this.ask(g, { before: h.older }, p => this.set(g, before(g.held!, p)))
    g.up = false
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
      if (!this.failed(g, e)) throw e
      return
    }
    if (g === this.gen) use(p)
  }

  /** The list of `g` is `h`, or, made anew (another file's), the list of a new `Gen`: which is returned. */
  private set(g: Gen, h: Held): Gen {
    const to = g.held !== undefined && g.held.made !== h.made ? new Gen(g.n + 1) : g
    to.held = h
    this.gen = to
    this.shown(h)
    return to
  }

  private failed(g: Gen, e: unknown): boolean {
    if (e instanceof SignedOut) return true
    if (e instanceof Unreachable) {
      if (g.held === undefined) this.shown(undefined, e)
      return true
    }
    if (!(e instanceof Refused)) return false
    this.gen = new Gen(g.n + 1)
    if (e.refusal.code === 'position.invalid') this.deps.again()
    else this.shown(undefined, e)
    return true
  }
}
