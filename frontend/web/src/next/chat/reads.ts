// A conversation's reads (page.md 21.2 rule 4; chat.md 4). Three ways, each one request in
// flight:
//
// - **The reader's read** (the view opens, a notice of chat, deliveries or agents, the stream's
//   first event, the tab shown again): with no list, the first page, back from the newest or
//   around the message jumped to; with a list that reaches the newest, **catching up**: page
//   after page from the forward position held until a page has no `newer`. A list that does
//   not reach the newest (after a jump) goes on from its bottom instead; a notice for it is
//   kept, and read once a page of going on reaches the newest. Then, with any list, **the rows
//   it draws are read again by id, in one request**: what changes with no new message (a
//   delivery's word, a place in the line, a root's count of replies) is read so. Until the
//   list says which rows it draws, those of its first page. **A row that comes into the view
//   and was not read since the last notice** (a page kept beside the view) asks for
//   this read once more; after one that failed it asks for nothing, until one is read.
// - **A held message is replaced whole by a later reading of it**, whichever way it came
//   (list.ts). **A notice that comes while a read is in flight makes that read stale**: the
//   view reads once more when it returns (live.ts, the reader's rule for every view).
// - **Up**: one page back from `older`, when the list draws a row near its top.
// - **On**: one page forward, when a list that does not reach the newest draws a row near its
//   bottom.
// - **Kept**: the list says which of its pages it keeps (`keep`: those of the rows near the
//   view, window.ts, and those a selection holds); the others are dropped, and read again on
//   the way back to them from the position their neighbour gave (list.ts). Nothing stops the
//   reads.
//
// Every forward read starts at the position the service gave for going that way (`newer`
// while more remains, else `upto`: list.ts `forward`), never at another field taken to be
// equal.
//
// **A read's answer is for the list shown when it was asked.** Each list is a generation
// (`Gen`) that owns everything it holds: its messages and positions, its page up and its page
// on under way, the notice it heard. A list read anew is a new generation with none of that
// set. An answer is checked against the generation shown and used in one step, with nothing
// awaited between; an answer of another generation is neither used nor clears anything, a
// failure as much as a page. A position no longer taken (`position.invalid`) ends its generation:
// the reader reads from the newest again. So does a list that is not here any more, which shows its
// frame. **Any other failure keeps the list that stands**, with the cards the user writes in, and
// what it holds: the page is told (page.md 11), and the next read goes on from there; with no list
// yet it shows its frame, and the next read starts again. A closed view's reads end the same way.
// An ask made of a list drawn before the last page came (not the list held) reads nothing.
// **To the newest** reads a list anew from the newest, as a refused position does.
// **A page's answer is for the edge it was asked from**: it is used, or its refusal handled,
// only while that edge's position is still the one it was asked with; once the list dropped
// that edge's page the answer is dropped, a page as much as a refusal, and catching up ends
// there (what it was for is read once a page reaches the newest again, as any notice heard
// while the list does not).
import { isNotHere, Refused, SignedOut, Unreachable } from '../api/client'
import type { Way } from '../api/calls'
import { going, type Life } from '../api/live'
import type { ChatPage, Message } from '../api/messages'
import type { Notice } from '../api/stream'
import { after, before, forward, keep, older, reread, start, type Held } from './list'

export interface Deps {
  read(way: Way): Promise<ChatPage>
  /** Messages by id, as a page gives them. */
  byId(ids: string[]): Promise<Message[]>
  /** Asks for the reader's read (once more, after the one in flight). */
  again(): void
  /** Why the page `up` or `on` asked by the scroll could not be read, undefined once it is; without one, nothing of the list is shown any more. */
  failed(e: unknown, of?: 'up' | 'on'): void
}

const code = (e: unknown) => (e instanceof Refused ? e.refusal.code : undefined)

/** One list, and what it has on its way. */
class Gen {
  held: Held | undefined
  /** A page up is on its way. */
  up = false
  /** A page on is on its way. */
  on = false
  /** A notice came while the list did not reach the newest: read once it does. */
  heard = false
  /** A message came that the reader has not met: a notice of chat while the list did not reach the newest, or one dropped with its page (`keep`). Said on "to the newest". */
  marked = false
  /** The ids of the rows the list draws (`drawn`). */
  drawn: readonly string[] = []
  /** The list's last message when the view last met its last row and the list reached the newest. */
  met: string | undefined
  /** The ids read since the last notice: asked for after it. A notice makes a new set. */
  fresh = new Set<string>()
  constructor(readonly n: number) {}
}

export class Reads {
  /** The list shown; none once the reads ended (the view closed). */
  private gen: Gen | null = new Gen(0)
  /** A list stands on the screen: the one shown, or the one before it while it is read anew. */
  private stands = false
  /**
   * The reader's read is on its way, or failed: then it is made again as live.ts says (a notice, the
   * strip's "try again", a pause after no answer), and no row that comes into the view asks for it.
   */
  private reading = false

  constructor(
    private readonly deps: Deps,
    /** The message the list opens around, once. */
    private at: string | undefined,
    /**
     * What to show: the list (with which list it is: a list read anew is a new one, and whether
     * "to the newest" says that something came: `marked`), or a failure.
     */
    private readonly shown: (held: Held | undefined, error?: unknown, made?: number, heard?: boolean) => void,
  ) {}

  /** A page asked by the scroll that did not come is not owed: the next scroll asks again. */
  private readonly notCome = (of: 'up' | 'on') => (e: unknown) => {
    if (!(e instanceof Unreachable)) this.deps.failed(e, of)
  }

  /** The reader's read; a row that came into the view meanwhile asks for the next, but not after one that failed. */
  async read(life: Life): Promise<void> {
    this.reading = true
    await this.pages(life)
    this.reading = false
    if (this.gen !== null) this.drawn(this.gen.drawn)
  }

  /** The first page, or catching up. */
  private async pages(life: Life): Promise<void> {
    const g = this.gen
    if (g === null) return
    if (g.held === undefined) {
      const way = this.at === undefined ? {} : { around: this.at }
      await this.page(g, way, p => {
        this.at = undefined
        g.drawn = p.messages.map(m => m.id)
        this.set(g, start(p))
      })
      return
    }
    // A list that does not reach the newest goes on from its bottom (`onward`), not here.
    if (!g.held.end) g.heard = true
    else {
      g.heard = false
      for (let more = true; more; ) {
        going(life)
        more = false
        const from = forward(g.held)
        const taken = await this.page(
          g,
          { after: from },
          p => {
            this.set(g, after(g.held!, p))
            more = p.newer !== undefined
          },
          () => g.held!.end && forward(g.held!) === from,
        )
        if (!taken && g === this.gen && !g.held.end) g.heard = true
      }
    }
    if (g !== this.gen || g.held === undefined) return
    const held = new Set(g.held.items.map(m => m.id))
    const ids = g.drawn.filter(id => held.has(id))
    if (ids.length === 0) return
    going(life)
    const { fresh } = g
    await this.ask(g, () => this.deps.byId(ids), now => {
      // Asked for, also one the service gives no more.
      for (const id of ids) fresh.add(id)
      const h = reread(g.held!, now)
      if (h !== g.held) this.set(g, h)
    })
  }

  /**
   * The rows the list draws now, by id: those the reader's read reads again, now if a notice came since one was read.
   * `met`: the newest message, while the list drawn reaches it and the view meets its last row.
   */
  drawn(ids: readonly string[], met?: string): void {
    const g = this.gen
    if (g === null) return
    g.drawn = ids
    g.met = met ?? g.met
    if (!this.reading && g.held?.items.some(m => !g.fresh.has(m.id) && ids.includes(m.id))) this.deps.again()
  }

  /** The list keeps its pages `from` to `to` (indexes in its pages), when it is the list `drawn` (no page came since). */
  keep(drawn: Held, from: number, to: number): void {
    const g = this.gen
    const h = g?.held
    if (g == null || h === undefined || h !== drawn) return
    const k = keep(h, from, to)
    if (k === h) return
    // The newest goes with its page and the view never met it: it came while the reader was up.
    if (h.end && !k.end) g.marked = h.items.at(-1)!.id !== g.met
    this.set(g, k)
  }

  /** One page back from the top of the list drawn, when it is the list held, there is one and none is on its way. */
  async older(drawn: Held): Promise<void> {
    const g = this.gen
    const h = g?.held
    const from = h === undefined ? undefined : older(h)
    if (g == null || from === undefined || g.up || h !== drawn) return
    g.up = true
    await this.page(
      g,
      { before: from },
      p => {
        this.set(g, before(g.held!, p))
        this.deps.failed(undefined, 'up')
      },
      () => older(g.held!) === from,
    ).catch(this.notCome('up'))
    g.up = false
  }

  /** One page on from the bottom of the list drawn, when it is the list held and does not reach the newest. */
  async onward(drawn: Held): Promise<void> {
    const g = this.gen
    const h = g?.held
    if (g == null || h === undefined || h.end || g.on || h !== drawn) return
    g.on = true
    const from = forward(h)
    await this.page(
      g,
      { after: from },
      p => {
        this.set(g, after(g.held!, p))
        this.deps.failed(undefined, 'on')
        // What was heard on the way is read now that the list reaches the newest.
        if (g.held!.end && g.heard) this.deps.again()
      },
      () => !g.held!.end && forward(g.held!) === from,
    ).catch(this.notCome('on'))
    g.on = false
  }

  /**
   * To the newest: the list is read anew from the newest (a new list; nothing of the old one's on
   * its way is used). What is shown stays until it comes; asked again before then, nothing more.
   */
  newest(): void {
    const g = this.gen
    if (g === null || g.held === undefined) return
    this.gen = new Gen(g.n + 1)
    this.at = undefined
    this.deps.again()
  }

  /** The view closed: nothing on its way is used, and nothing more is read. */
  close(): void {
    this.gen = null
  }

  /**
   * One request for the list `g`; its answer is used (`use`) or handled as a failure only while
   * `g` is the list shown and, for a page, while the edge it was asked from is still there
   * (`edge`), checked in the same step. A failure that is not the list's to handle (a read stopped
   * because its view closed or hid, or one without an answer, which is owed) goes on up. Whether
   * the answer was used.
   */
  private async ask<T>(g: Gen, request: () => Promise<T>, use: (answer: T) => void, edge: () => boolean = () => true): Promise<boolean> {
    let p: T
    try {
      p = await request()
    } catch (e) {
      if (g !== this.gen || !edge()) return false
      if (!this.failed(g, e)) throw e
      return false
    }
    if (g !== this.gen || !edge()) return false
    use(p)
    return true
  }

  /** One page for the list `g` (`ask`). */
  private page(g: Gen, way: Way, use: (p: ChatPage) => void, edge?: () => boolean): Promise<boolean> {
    const { fresh } = g
    return this.ask(g, () => this.deps.read(way), p => {
      for (const m of p.messages) fresh.add(m.id)
      use(p)
    }, edge)
  }

  private set(g: Gen, h: Held) {
    g.held = h
    this.stands = true
    // A list that reaches the newest has read what was heard.
    if (h.end) g.marked = false
    this.shown(h, undefined, g.n, g.marked)
  }

  /**
   * A notice (somewhere: a notice says nothing of where), or none with the stream back: what was
   * read before it may have changed, a card's state as much as a message. One of chat is said
   * while the list does not reach the newest, for "to the newest". It reads nothing; the
   * reader's read does.
   */
  heard(n?: Notice): void {
    const g = this.gen
    if (g === null) return
    g.fresh = new Set()
    if (!n?.kinds.includes('chat') || g.held === undefined || g.held.end || g.marked) return
    g.marked = true
    this.shown(g.held, undefined, g.n, true)
  }

  /**
   * A failure for the list shown; false when it is not this list's to handle. No answer, or a
   * failure the service answered with: the list that stands stays, also while it is read anew (with
   * none, the failure is shown), and the reader owes the read or tells of it. The session ended: the
   * page is leaving. A position no longer taken reads from the newest again (what is shown stays
   * until then); a list no longer here is replaced with its frame, and the next read starts again.
   */
  private failed(g: Gen, e: unknown): boolean {
    if (e instanceof SignedOut) return true
    if (e instanceof Unreachable) {
      if (!this.stands) this.shown(undefined, e)
      return false
    }
    if (!(e instanceof Refused)) return false
    if (this.stands && !isNotHere(e) && code(e) !== 'position.invalid') return false
    this.gen = new Gen(g.n + 1)
    if (code(e) === 'position.invalid') this.deps.again()
    else {
      this.stands = false
      this.deps.failed(undefined)
      this.shown(undefined, e)
    }
    return true
  }
}
