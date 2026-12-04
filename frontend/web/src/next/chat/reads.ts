// A conversation's reads (page.md 21.2 rule 4; chat.md 4). Three ways, each one request in
// flight:
//
// - **The reader's read** (the view opens, a notice, the stream's first event, the tab shown
//   again): with no list, the first page, back from the newest or around the message jumped to;
//   with a list that reaches the newest, **catching up**: page after page from the forward
//   position held until a page has no `newer`. A list that does not reach the newest (after a
//   jump) goes on from its bottom instead; a notice for it is kept, and read once a page of
//   going on reaches the newest.
// - **Up**: one page back from `older`, when the list draws a row near its top.
// - **On**: one page forward, when a list that does not reach the newest draws a row near its
//   bottom.
//
// Every forward read starts at the position the service gave for going that way (`newer`
// while more remains, else `upto`: list.ts `forward`), never at another field taken to be
// equal.
//
// **A read's answer is for the list shown when it was asked.** Once that list is gone (read
// anew after a refused position, ended by a failure, closed with its view), the answer changes
// nothing: a page as much as a failure, so a late failure never replaces the list shown and
// another page machine asks for the page's reload once, from the list still shown. An ask made
// of a list drawn before the last page came (its first or last message no longer the list's)
// reads nothing. A position the service no longer takes (`position.invalid`) has the reader
// read from the newest again; another page machine reloads the page (page.md 21.2, "Chat").
import { Refused, SignedOut, Unreachable } from '../api/client'
import type { Way } from '../api/calls'
import { going, type Life } from '../api/live'
import type { ChatPage } from '../api/types'
import { after, before, forward, start, type Held } from './list'

export interface Deps {
  read(way: Way): Promise<ChatPage>
  /** The page machine changed under the page. */
  reload(): void
  /** Asks for the reader's read (once more, after the one in flight). */
  again(): void
}

const code = (e: unknown) => (e instanceof Refused ? e.refusal.code : undefined)

/** What a read gave for a list no longer shown. */
const GONE = Symbol('gone')

export class Reads {
  private held: Held | undefined
  /** Counts the lists made: an answer for an earlier one changes nothing. */
  private made = 0
  private up = false
  private on = false
  /** A notice came while the list did not reach the newest: read once it does. */
  private heard = false

  constructor(
    private readonly deps: Deps,
    /** The message the list opens around, once. */
    private at: string | undefined,
    /** What to show: the list (with which list it is: a list read anew is a new one), or a failure. */
    private readonly shown: (held: Held | undefined, error?: unknown, made?: number) => void,
  ) {}

  /** The reader's read: the first page, or catching up. */
  async read(life: Life): Promise<void> {
    if (this.held === undefined) {
      const p = await this.ask(this.at === undefined ? {} : { around: this.at })
      if (p === GONE) return
      this.at = undefined
      this.set(start(p))
      return
    }
    // A list that does not reach the newest goes on from its bottom (`onward`), not here.
    if (!this.held.end) {
      this.heard = true
      return
    }
    this.heard = false
    for (let first = true; ; first = false) {
      if (!first) going(life)
      const p = await this.ask({ after: forward(this.held) })
      if (p === GONE) return
      this.set(after(this.held!, p))
      if (p.newer === undefined) return
    }
  }

  /** One page back from the top of the list that starts at `first`, when there is one and none is on its way. */
  async older(first: string): Promise<void> {
    const h = this.held
    if (h?.older === undefined || this.up || h.items[0]?.id !== first) return
    this.up = true
    try {
      const p = await this.ask({ before: h.older })
      if (p !== GONE) this.set(before(this.held!, p))
    } finally {
      this.up = false
    }
  }

  /** One page on from the bottom of the list that ends at `last`, when it does not reach the newest. */
  async onward(last: string): Promise<void> {
    const h = this.held
    if (h === undefined || h.end || this.on || h.items[h.items.length - 1]?.id !== last) return
    this.on = true
    try {
      const p = await this.ask({ after: forward(h) })
      if (p === GONE) return
      this.set(after(this.held!, p))
      // What was heard on the way is read now that the list reaches the newest.
      if (this.held!.end && this.heard) this.deps.again()
    } finally {
      this.on = false
    }
  }

  /** The view closed: whatever is on its way changes nothing. */
  close(): void {
    this.made++
    this.held = undefined
  }

  /**
   * One request for the list shown now, and its answer: the page, or GONE when that list is no
   * longer shown (whatever came: a page or a failure) or the failure ended it. A failure that is
   * not this list's to handle (a read stopped because its view closed or hid) goes on up.
   */
  private async ask(way: Way): Promise<ChatPage | typeof GONE> {
    const made = this.made
    try {
      const p = await this.deps.read(way)
      return made === this.made ? p : GONE
    } catch (e) {
      if (made !== this.made) return GONE
      if (!this.failed(e)) throw e
      return GONE
    }
  }

  private set(h: Held) {
    this.held = h
    this.shown(h, undefined, this.made)
  }

  /**
   * A failure for the list shown; false when it is not this list's to handle. The service
   * unreachable: what is shown stays (with nothing shown, the failure is). The session ended:
   * the page is leaving. Any refusal ends the list: another page machine reloads the page; a
   * position no longer taken reads from the newest again (what is shown stays until then); any
   * other replaces the list with its frame, and the next read starts again.
   */
  private failed(e: unknown): boolean {
    if (e instanceof SignedOut) return true
    if (e instanceof Unreachable) {
      if (this.held === undefined) this.shown(undefined, e)
      return true
    }
    if (!(e instanceof Refused)) return false
    this.made++
    this.held = undefined
    if (code(e) === 'chat.other_page_machine') this.deps.reload()
    else if (code(e) === 'position.invalid') this.deps.again()
    else this.shown(undefined, e)
    return true
  }
}
