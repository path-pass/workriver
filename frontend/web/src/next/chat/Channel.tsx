// A conversation's list (page.md 7.1, 21.4's P2a): its messages as real rows, each at its real
// size, opened at the newest and held at its bottom, or around the message the address jumps
// to, held at the view's middle (3.3); its place has one writer (hold.ts). When the view comes
// within its height of the top it pages up; of the bottom of a list that does not reach the
// newest, it goes on; a list that reaches the newest catches up by the reader (reads.ts). Each
// row is a message as Message.tsx draws it, its chips looked up in the names its pages came with
// and in the conversation's agents (agents.ts).
//
// The page's marks (perf.md 5, `?perf=1`): `chat:mount` when the list first draws messages,
// `chat:bottom` when it is first aligned to the bottom, `chat:at` when the message jumped to is
// drawn, `chat:older` when an older page is drawn above.
import { Component, memo, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode, type RefObject } from 'react'
import * as calls from '../api/calls'
import type { Reader } from '../api/live'
import { useLive, useLiveContext } from '../api/useLive'
import { Button } from '@/ui/primitives/button'
import { FailedRead, isNotHere, NotHere, Placeholder } from '../app/frames'
import { perfMark } from '../app/perf'
import { unnamed } from '../app/route'
import type { Agents } from './agents'
import { Holder, type Meets } from './hold'
import type { Message } from '../api/types'
import type { Held } from './list'
import { MessageRow, PendingContext, SeenContext } from './Message'
import { OpenedContext, type Opened } from './opened'
import { Seen } from './seen'
import { pendingId, usePending, type Outbox } from './outbox'
import { RefsContext, type Lookup } from './refs'
import { Reads } from './reads'
import { windowOf } from './window'
import { useChatText } from './text'

/** The conversation shown: a project's channel or an intent's, or a thread of it (`root`). */
export interface ChannelOf {
  project: string
  intent?: string
  root?: string
}

/**
 * The list of `of`, opened around `at` when the address names a message; a thread's `head` above
 * it. What the user sent from here and the list does not show written yet (`outbox`) is drawn
 * at its bottom once the list reaches the newest.
 */
export function Channel({ of, at, head, agents, outbox, opened }: { of: ChannelOf; at?: string; head?: ReactNode; agents: Agents; outbox: Outbox; opened: Opened }) {
  const live = useLiveContext()
  const [shown, setShown] = useState<{ held?: Held; error?: unknown; made?: number; heard?: boolean }>({})
  const reads = useRef<Reads | null>(null)
  const reader = useRef<Reader | null>(null)
  const place: calls.Conversation = useMemo(
    () => (of.intent ? { channel: 'intent', id: of.intent, root: of.root } : { channel: 'project', id: of.project, root: of.root }),
    [of.project, of.intent, of.root],
  )
  useEffect(() => {
    let alive = true
    const r = new Reads(
      { read: way => calls.chat(place, way), byId: calls.beginnings, again: () => reader.current?.poke() },
      at,
      (held, error, made, heard) => alive && setShown({ held, error, made, heard }),
    )
    reads.current = r
    // What a row shows changes with a message (chat), a delivery, an agent's state, or the
    // record a card shows (work: a task, a finding; inputs: a gate's answers, a request).
    reader.current = live.open({ kinds: ['chat', 'deliveries', 'agents', 'work', 'inputs'], read: life => r.read(life), heard: n => n.kinds.includes('chat') && r.chat() })
    return () => {
      alive = false
      r.close()
      live.closeView(reader.current!)
      reader.current = null
    }
  }, [live, place, at])
  const { held: read, error, made, heard } = shown
  // To the newest (the control, or a send from a list that does not reach it): with a message
  // named, the address names none, and the conversation is shown anew from the newest; with none,
  // the list is read anew from the newest.
  const newest = () => (at !== undefined ? unnamed() : reads.current?.newest())
  // What counts as read (seen.ts): the user's unread messages here, read on each chat notice.
  const [markFailed, setMarkFailed] = useState<unknown>(undefined)
  const seen = useMemo(() => new Seen(place, setMarkFailed), [place])
  useEffect(() => {
    seen.open()
    return () => seen.close()
  }, [seen])
  // One page, the oldest unread: the place is read up to them first, and marking them read is a
  // chat notice that reads the next.
  const unread = useLive(`unread:${place.channel}:${place.id}:${place.root ?? ''}`, ['chat'], async () => (await calls.unread(place)).items)
  useEffect(() => {
    if (unread.data) seen.setUnread(unread.data)
  }, [unread.data, seen])
  const pending = usePending(outbox)
  // A message sent from a list that does not reach the newest: the list is read from the newest,
  // where its row is drawn. Those pending before the list was shown do not move it.
  const sent = useRef(new Set(pending.map(p => p.draft)))
  useEffect(() => {
    const fresh = pending.some(p => !sent.current.has(p.draft))
    for (const p of pending) sent.current.add(p.draft)
    if (fresh && read !== undefined && !read.end) newest()
    // `newest` is the same act each render.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pending, read])
  useEffect(() => {
    if (read) outbox.written(read.items)
  }, [read, outbox])
  // The rows drawn: the list read, and below it, once it reaches the newest, what the user sent
  // that it does not show written yet. Those are the drawing's alone: the pages, read on and
  // kept, are the list read.
  const items = useMemo(() => {
    if (read === undefined || !read.end) return read?.items
    const drafts = new Set(read.items.map(m => m.draft))
    const drawn = pending.filter(p => !drafts.has(p.draft)).map(p => p.message)
    return drawn.length === 0 ? read.items : [...read.items, ...drawn]
  }, [read, pending])
  const byDraft = useMemo(() => ({ outbox, get: (draft: string) => pending.find(p => p.draft === draft) }), [outbox, pending])
  const lookup = useMemo<Lookup>(() => ({ project: of.project, names: read?.names, agents: agents.byId }), [of.project, read?.names, agents.byId])
  if (read === undefined || items === undefined) {
    if (error === undefined) return <Placeholder />
    return isNotHere(error) ? <NotHere /> : <FailedRead error={error} retry={() => reader.current?.poke()} />
  }
  // A list read anew (from the newest, after a position was refused) is drawn anew.
  return (
    <RefsContext.Provider value={lookup}>
      <PendingContext.Provider value={byDraft}>
      <SeenContext.Provider value={seen}>
      <OpenedContext.Provider value={opened}>
      {head}
      {agents.error !== undefined && <FailedRead error={agents.error} retry={agents.retry} />}
      {unread.error !== undefined && <FailedRead error={unread.error} retry={unread.retry} />}
      {markFailed !== undefined && (
        <FailedRead
          error={markFailed}
          retry={() => {
            setMarkFailed(undefined)
            seen.retry()
          }}
        />
      )}
      <List key={made} held={read} items={items} at={at} reads={() => reads.current} heard={heard === true} toNewest={newest} />
      </OpenedContext.Provider>
      </SeenContext.Provider>
      </PendingContext.Provider>
    </RefsContext.Provider>
  )
}

/** The rows; tells the holder just before a commit changes them (React's one hook for that moment). */
class Rows extends Component<{ hold: RefObject<Holder | null>; children: ReactNode }> {
  getSnapshotBeforeUpdate() {
    this.props.hold.current?.before()
    return null
  }
  componentDidUpdate() {}
  render() {
    return this.props.children
  }
}

/** A row drawn again only when its message or whether it is the one jumped to changes: a page put drawn the page alone. */
const Row = memo(MessageRow)

function List({ held, items, at, reads, heard, toNewest }: { held: Held; items: readonly Message[]; at?: string; reads: () => Reads | null; heard: boolean; toNewest: () => void }) {
  const { t } = useChatText()
  // The marks of the list's opening and of each older page drawn (perf.md 5).
  const marked = useRef({ mount: false, bottom: false, at: false })
  const empty = items.length === 0
  // Rows that come at the bottom of a list that reached the newest before they came are new
  // messages; any other are a page read on, which the list at its bottom does not follow.
  const given = useRef(held)
  const news = given.current.end && held.end
  const scroller = useRef<HTMLDivElement>(null)
  const box = useRef<HTMLDivElement>(null)
  const hold = useRef<Holder | null>(null)
  // What the list asks of its reads, by what the view meets (each time it is put or scrolled).
  const ask = useRef<(m: Meets) => void>(() => {})
  ask.current = m => {
    const r = reads()
    if (r === null || m.first < 0) return
    // The page of each row: rows past the pages held (the user's own, not written yet) are the last page's.
    const of: number[] = []
    held.pages.forEach((p, k) => p.items.forEach(() => of.push(k)))
    const page = (row: number) => of[row] ?? held.pages.length - 1
    const meets = [page(m.first), page(m.last)] as const
    r.drawn(held.pages.slice(meets[0], meets[1] + 1).flatMap(p => p.items.map(x => x.id)))
    // The pages of the zone's rows are kept, the others dropped, and a page is read at an end the
    // zone reaches past (window.ts). The ends of a selection keep their pages too, and those
    // between them and the zone, until it is collapsed; the reads go on.
    const w = windowOf(
      held.pages.map(p => p.items.length),
      box.current!.children.length,
      m.zone,
    )
    const kept = [w.from, w.to, ...guarded(box.current!).map(page)]
    const from = Math.min(...kept)
    const to = Math.max(...kept)
    // The pages at the ends are asked for of the list drawn, before what is kept changes it.
    if (w.older) void r.older(held)
    if (w.onward && !held.end) void r.onward(held)
    r.keep(held, from, to)
  }
  useLayoutEffect(() => {
    if (empty) return
    const jumped = at !== undefined && items.some(m => m.id === at)
    const h = new Holder(scroller.current!, box.current!, jumped ? { at: 'centre', id: at } : { at: 'bottom' }, held.end, m => ask.current(m))
    hold.current = h
    return () => {
      h.close()
      hold.current = null
    }
    // The holder is made once for the list's rows; it reads what changes through `ask`.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [empty])
  useLayoutEffect(() => {
    const was = given.current
    given.current = held
    const h = hold.current
    if (h === null) return
    h.reaches = held.end
    if (!news) h.letGo()
    h.committed()
    const m = marked.current
    if (!m.mount) {
      m.mount = true
      perfMark('chat:mount')
    }
    if (!m.bottom && h.place.at === 'bottom') {
      m.bottom = true
      perfMark('chat:bottom')
    }
    if (!m.at && at !== undefined && items.some(x => x.id === at)) {
      m.at = true
      perfMark('chat:at')
    }
    const first = was.items[0]
    if (first !== undefined && items.findIndex(x => x.id === first.id) > 0) perfMark('chat:older')
  })
  if (empty) {
    return (
      <p className="px-4 py-6 text-sm text-ink-2" data-conversation-list="" data-count={0}>
        {t('empty')}
      </p>
    )
  }
  return (
    <div className="relative min-h-0 flex-1" data-conversation-list="" data-count={items.length} data-first={items[0]!.id} data-last={items[items.length - 1]!.id} data-end={held.end ? '' : undefined} role="log" aria-label={t('list')}>
      <div ref={scroller} className="h-full overflow-y-auto [overflow-anchor:none]" tabIndex={0} data-scroller="">
        {/* A pixel below the last row: the scroll range is whole pixels, a row's height need not be. */}
        <div ref={box} className="pb-px" data-rows="">
          <Rows hold={hold}>
            {/* A message sent from here is one row from its draft on: the row drawn for it becomes
                the written one, so the reader's row held across that change is not lost. */}
            {items.map(m => (
              <div key={m.draft !== null ? pendingId(m.draft) : m.id} data-row={m.id}>
                <Row m={m} at={m.id === at} />
              </div>
            ))}
          </Rows>
        </div>
      </div>
      {/* Away from the newest: the way back to it, marked once a notice came (nothing knows how many). */}
      {!held.end && (
        <Button size="sm" variant="secondary" className="absolute right-4 bottom-3 shadow-sm" data-to-newest="" data-heard={heard ? '' : undefined} aria-label={heard ? t('toNewestHeard') : undefined} onClick={toNewest}>
          {t('toNewest')}
          {heard && <span className="size-1.5 rounded-full bg-primary" aria-hidden />}
        </Button>
      )}
    </div>
  )
}

/** The rows (indexes in `box`) that hold an end of the selection. */
function guarded(box: HTMLElement): number[] {
  const s = document.getSelection()
  if (s === null || s.isCollapsed) return []
  const rows = [...box.children]
  return [s.anchorNode, s.focusNode].map(n => rows.findIndex(r => n !== null && r.contains(n))).filter(k => k >= 0)
}
