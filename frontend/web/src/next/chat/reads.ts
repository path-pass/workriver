// A conversation's reads (page.md 21.2 rule 4; chat.md 4). Three ways, each one request in
// flight:
//
// - **The reader's read** (the view opens, a notice, the stream's first event, the tab shown
//   again): with no list, the first page, back from the newest or around the message jumped to;
//   with a list that reaches the newest, **catching up**: after the `upto` held, then after each
//   answer's `newer` until an answer has none, holding the last `upto`. A list that does not
//   reach the newest (after a jump) goes on from its bottom instead, so a notice reads nothing
//   for it.
// - **Up**: one page back from `older`, when the list draws a row near its top.
// - **On**: one page after `upto`, when a list that does not reach the newest draws a row near
//   its bottom.
//
// A position the service no longer takes (`position.invalid`: a position of an earlier start
// or another content) has the reader read from the newest again; a read under another page
// machine reloads the page (page.md 21.2, "Chat"). A page that comes for a list read again
// meanwhile is not put into the new one, and an ask made of a list drawn before the last page
// came (its first or last message no longer the list's) reads nothing.
import { Refused, SignedOut, Unreachable } from '../api/client'
import type { Way } from '../api/calls'
import { going, type Life } from '../api/live'
import type { ChatPage } from '../api/types'
import { after, before, start, type Held } from './list'

export interface Deps {
  read(way: Way): Promise<ChatPage>
  /** The page machine changed under the page. */
  reload(): void
  /** Asks for the reader's read (once more, after the one in flight). */
  again(): void
}

const code = (e: unknown) => (e instanceof Refused ? e.refusal.code : undefined)

export class Reads {
  private held: Held | undefined
  /** Counts the lists made: a page read for an earlier one is dropped. */
  private made = 0
  private up = false
  private on = false

  constructor(
    private readonly deps: Deps,
    /** The message the list opens around, once. */
    private at: string | undefined,
    /** What to show: the list (with which list it is: a list read anew is a new one), or a failure. */
    private readonly shown: (held: Held | undefined, error?: unknown, made?: number) => void,
  ) {}

  /** The reader's read: the first page, or catching up. */
  async read(life: Life): Promise<void> {
    const made = this.made
    try {
      if (this.held === undefined) {
        const p = await this.deps.read(this.at === undefined ? {} : { around: this.at })
        if (made !== this.made) return
        this.at = undefined
        this.set(start(p))
        return
      }
      // A list that does not reach the newest goes on from its bottom (`onward`), not here.
      if (!this.held.end) return
      for (let first = true; ; first = false) {
        if (!first) going(life)
        const p = await this.deps.read({ after: this.held.upto })
        if (made !== this.made) return
        this.set(after(this.held, p))
        if (p.newer === undefined) return
      }
    } catch (e) {
      if (!this.failed(e)) throw e
    }
  }

  /** One page back from the top of the list that starts at `first`, when there is one and none is on its way. */
  async older(first: string): Promise<void> {
    const h = this.held
    if (h?.older === undefined || this.up || h.items[0]?.id !== first) return
    this.up = true
    const made = this.made
    try {
      const p = await this.deps.read({ before: h.older })
      if (made === this.made) this.set(before(this.held!, p))
    } catch (e) {
      this.failed(e)
    } finally {
      this.up = false
    }
  }

  /** One page on from the bottom of the list that ends at `last`, when it does not reach the newest. */
  async onward(last: string): Promise<void> {
    const h = this.held
    if (h === undefined || h.end || this.on || h.items[h.items.length - 1]?.id !== last) return
    this.on = true
    const made = this.made
    try {
      const p = await this.deps.read({ after: h.upto })
      if (made === this.made) this.set(after(this.held!, p))
    } catch (e) {
      this.failed(e)
    } finally {
      this.on = false
    }
  }

  private set(h: Held) {
    this.held = h
    this.shown(h, undefined, this.made)
  }

  /**
   * A read that failed; false when it is not this list's to handle (a read stopped because its
   * view closed or hid). The service unreachable: what is shown stays (with nothing shown, the
   * failure is). The session ended: the page is leaving. Another page machine: the page reloads.
   * A position no longer taken: the list is read from the newest again (what is shown stays
   * until then). Any other refusal replaces the list with its frame; the next read starts again.
   */
  private failed(e: unknown): boolean {
    if (e instanceof SignedOut) return true
    if (e instanceof Unreachable) {
      if (this.held === undefined) this.shown(undefined, e)
      return true
    }
    if (!(e instanceof Refused)) return false
    if (code(e) === 'chat.other_page_machine') {
      this.deps.reload()
      return true
    }
    this.made++
    this.held = undefined
    if (code(e) === 'position.invalid') this.deps.again()
    else this.shown(undefined, e)
    return true
  }
}
