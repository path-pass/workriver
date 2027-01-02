// A conversation's list (page.md 7.1, 21.4's P2a): its messages as real rows, opened at the
// newest or around the message the address jumps to (3.3). Its scrolling is shadcn's message
// scroller's (@shadcn/react): at its end it follows new messages, and it keeps the reader's row
// when a page comes above. When the view comes within its height of the top it pages up; of the
// bottom of a list that does not reach the newest, it goes on; a list that reaches the newest
// catches up by the reader (reads.ts). Each row is a message as Message.tsx draws it, its chips
// looked up in the names its pages came with and in the conversation's agents (agents.ts).
//
// The page's marks (perf.md 5, `?perf=1`): `chat:mount` when the list first draws messages,
// `chat:bottom` when it is first put at the bottom, `chat:at` when the message jumped to is
// drawn, `chat:older` when an older page is drawn above.
import { createContext, memo, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { flushSync } from 'react-dom'
import * as calls from '../api/calls'
import { isNotHere } from '../api/client'
import type { Reader } from '../api/live'
import type { Message } from '../api/messages'
import { useLive, useLiveContext } from '../api/useLive'
import { Button } from '@/ui/primitives/button'
import { MessageScroller, MessageScrollerContent, MessageScrollerItem, MessageScrollerProvider, MessageScrollerViewport, useMessageScroller } from '@/ui/primitives/message-scroller'
import { FailedRead, NotHere, Placeholder } from '../app/frames'
import { perfMark } from '../app/perf'
import { unnamed } from '../app/route'
import type { Agents } from './agents'
import { betweenAgents, fold, isFold, type Drawn, type Fold } from './fold'
import type { Held } from './list'
import { ListedRow, PendingContext, SeenContext } from './Message'
import { OpenedContext, useOpenedIn, type Opened } from './opened'
import { Seen } from './seen'
import { pendingId, sentSince, usePending, writtenAs, type Outbox } from './outbox'
import { RefsContext, type Lookup } from './refs'
import { Reads } from './reads'
import { pageOf, windowOf, type Zone } from './window'
import { useChatText } from './text'

/**
 * Whether the messages between agents are shown: one choice for channels and threads. A link
 * shows just its target, and a press on a run just that run, without changing this choice.
 */
export const ShowBetweenAgents = createContext(false)
const NONE: ReadonlySet<string> = new Set()

/** The conversation shown: a project's channel or an intent's, or a thread of it (`root`). */
export interface ChannelOf {
  project: string
  intent?: string
  root?: string
}

/**
 * The list of `of`, opened around `at` when the address names a message; a thread's `head` above
 * it. What the user sent from here and the list does not show written yet (`outbox`) is drawn
 * at its bottom once the list reaches the newest. Read at once, drawn once `ready` (Talk).
 * `onRead`: told the messages it holds, each time they change.
 */
export function Channel({ of, at, head, agents, ready, outbox, opened, onRead }: { of: ChannelOf; at?: string; head?: ReactNode; agents: Agents; ready: boolean; outbox: Outbox; opened: Opened; onRead?: (items: readonly Message[]) => void }) {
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
      { read: way => calls.chat(place, way), byId: calls.beginnings, again: () => reader.current?.poke(), failed: (e, of) => reader.current?.failed(e, of) },
      at,
      (held, error, made, heard) => alive && setShown({ held, error, made, heard }),
    )
    reads.current = r
    // What a row shows changes with a message (chat), a delivery, an agent's state, or the
    // record a card shows (work: a task, a finding; inputs: a gate's answers, a request).
    reader.current = live.open({ kinds: ['chat', 'deliveries', 'agents', 'work', 'inputs', 'projects'], read: life => r.read(life), heard: n => r.heard(n) })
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
  const { seen, failed: readFailed } = useSeen(place)
  const pending = usePending(outbox)
  // A message sent from a list that does not reach the newest: the list is read from the newest,
  // where its row is drawn. Those pending before the list was shown do not move it.
  const sent = useRef(new Set(pending.map(p => p.draft)))
  useEffect(() => {
    const { fresh, now } = sentSince(sent.current, pending)
    sent.current = now
    if (fresh && read !== undefined && !read.end) newest()
    // `newest` is the same act each render.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pending, read])
  // Also once a receipt came: of an answer in a question's card the list may have had the message before.
  useEffect(() => {
    if (read) outbox.written(read.items)
  }, [read, outbox, pending])
  useEffect(() => {
    if (read) onRead?.(read.items)
  }, [read, onRead])
  // The rows drawn: the list read, and below it, once it reaches the newest, what the user sent
  // that it does not show written yet. Those are the drawing's alone: the pages, read on and
  // kept, are the list read.
  const all = useContext(ShowBetweenAgents)
  const [unfolded, unfold] = useOpenedIn(opened, '', 'unfolded', NONE)
  const headed = head !== undefined
  const drawn = useMemo(() => {
    if (!read) return
    const { rows, sizes } = fold(read.pages, read.end, { all, opened: unfolded, at, root: of.root, headed })
    if (read.end && pending.length > 0) {
      for (const p of pending) if (!writtenAs(p, read.items)) rows.push(p.message)
    }
    return { rows, sizes }
  }, [read, pending, all, unfolded, at, of.root, headed])
  const byDraft = useMemo(() => ({ outbox, get: (draft: string) => pending.find(p => p.draft === draft) }), [outbox, pending])
  const lookup = useMemo<Lookup>(() => ({ project: of.project, names: read?.names, agents: agents.byId }), [of.project, read?.names, agents.byId])
  if (read === undefined || drawn === undefined || !ready) {
    if (error === undefined || read !== undefined) return <Placeholder />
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
      {readFailed}
      <List key={made} held={read} {...drawn} at={at} reads={() => reads.current} heard={heard === true} toNewest={newest} unfold={f => unfold(new Set([...unfolded, ...f.folded]))} />
      </OpenedContext.Provider>
      </SeenContext.Provider>
      </PendingContext.Provider>
    </RefsContext.Provider>
  )
}

/** What was seen on screen since the page was loaded, in whichever view of its place. */
const SEEN = new Set<string>()

/** What counts as read in `place` (seen.ts): the user's unread messages there, read on each chat notice. `failed`: that read or a mark that did not get through, with "try again". */
export function useSeen(place: calls.Conversation): { seen: Seen; failed: ReactNode } {
  const [markFailed, setMarkFailed] = useState<unknown>(undefined)
  const seen = useMemo(() => new Seen(place, setMarkFailed, undefined, SEEN), [place])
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
  return {
    seen,
    failed: <>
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
    </>,
  }
}

/** A row drawn again only when its message or whether it is the one jumped to changes: a page put drawn the page alone. */
const Row = memo(ListedRow)

/** What the view meets: its rows (indexes among the rows), and the zone's (window.ts). */
interface Meets {
  first: number
  last: number
  zone: Zone
}

/** The rows in `box`, without the scroller's own spacer. */
const rowsOf = (box: HTMLElement) => [...box.children].filter(r => (r as HTMLElement).dataset.row !== undefined)

/** What the view of `scroller` meets of the rows in `box`, and the zone: the view and one view's height on each side of it. */
function meetsOf(scroller: HTMLElement, box: HTMLElement): Meets {
  const v = scroller.getBoundingClientRect()
  const top = v.top - scroller.clientHeight
  const bottom = v.bottom + scroller.clientHeight
  const rows = rowsOf(box).map(r => r.getBoundingClientRect())
  let first = -1
  let last = -1
  const zone = { first: -1, last: -1 }
  rows.forEach((b, k) => {
    if (b.bottom > v.top && b.top < v.bottom) {
      if (first < 0) first = k
      last = k
    }
    if (b.bottom > top && b.top < bottom) {
      if (zone.first < 0) zone.first = k
      zone.last = k
    }
  })
  if (rows.length > 0 && rows[0]!.top > top) zone.first = -1
  if (rows.length > 0 && rows[rows.length - 1]!.bottom < bottom) zone.last = rows.length
  return { first, last, zone }
}

interface ListProps {
  held: Held
  rows: readonly Drawn[]
  sizes: number[]
  at?: string
  reads: () => Reads | null
  heard: boolean
  toNewest: () => void
  unfold: (f: Fold) => void
}

/**
 * The list's scrolling is shadcn's message scroller's: it opens at its end, follows new messages
 * while the reader is at the bottom of a list that reaches the newest (a page read on below one
 * that does not is not followed), and keeps the reader's row when a page comes above.
 */
function List(props: ListProps) {
  const { t } = useChatText()
  // With no drawn row the scroller cannot ask for either edge. Follow the service's
  // positions until a row can take over or both ends have been reached.
  const { held, rows, reads } = props
  useEffect(() => {
    if (rows.length > 0) return
    const r = reads()
    r?.drawn(held.items.map(m => m.id))
    void r?.older(held)
    void r?.onward(held)
  }, [held, rows, reads])
  if (rows.length === 0) {
    if (held.pages[0]!.older !== undefined || !held.end) return <Placeholder />
    return (
      <p className="px-4 py-6 text-sm text-ink-2" data-conversation-list="" data-count={0}>
        {t('empty')}
      </p>
    )
  }
  return (
    <MessageScrollerProvider autoScroll={props.held.end}>
      <Rows {...props} />
    </MessageScrollerProvider>
  )
}

function Rows({ held, rows: items, sizes, at, reads, heard, toNewest, unfold }: ListProps) {
  const { t } = useChatText()
  const messages = items.filter((r): r is Message => !isFold(r))
  const was = useRef<ReadonlyMap<string, string>>(new Map())
  const keys = keysOf(messages, was.current)
  useLayoutEffect(() => void (was.current = keys))
  const { scrollToMessage } = useMessageScroller()
  // The marks of the list's opening and of each older page drawn (perf.md 5).
  const marked = useRef({ mount: false, bottom: false, at: false })
  const given = useRef(items)
  const scroller = useRef<HTMLDivElement>(null)
  const box = useRef<HTMLDivElement>(null)
  // What the list asks of its reads, by what the view meets.
  const ask = useRef<(m: Meets) => void>(() => {})
  ask.current = m => {
    const r = reads()
    if (r === null || m.first < 0) return
    const page = (row: number) => pageOf(sizes, row)
    const drawn = rowsOf(box.current!)
    // A first reply that is shown brings a folded root back, even on a page kept just outside the view.
    const first = page(m.first)
    const last = page(m.last)
    r.drawn(held.pages.flatMap((p, k) => {
      if (k >= first && k <= last) return p.items.map(x => x.id)
      return p.items.filter(x => x.place.root === null && betweenAgents(x) && !x.replies_shown).map(x => x.id)
    }), held.end && m.last === drawn.length - 1 ? held.items.at(-1)!.id : undefined)
    // The pages of the zone's rows are kept, the others dropped, and a page is read at an end the
    // zone reaches past (window.ts). The ends of a selection keep their pages too, and those
    // between them and the zone, until it is collapsed; the reads go on.
    const w = windowOf(sizes, drawn.length, m.zone, held.end)
    const kept = [w.from, w.to, ...guarded(box.current!).map(page)]
    const from = Math.min(...kept)
    const to = Math.max(...kept)
    // The pages at the ends are asked for of the list drawn, before what is kept changes it;
    // asked only: what is kept changes now, whether or not they have come.
    if (w.older) void r.older(held)
    if (w.onward && !held.end) void r.onward(held)
    const top = drawn[m.first]
    if (from === 0 || !top) return r.keep(held, from, to)
    // A page goes above. WebKit does not always keep the rows in place then, so the row at the
    // view's top is put back where it was; in one step, so that no scrolling comes between.
    const y = top.getBoundingClientRect().top
    flushSync(() => r.keep(held, from, to))
    const off = top.getBoundingClientRect().top - y
    if (top.isConnected && Math.abs(off) > 1) scroller.current!.scrollTop += off
  }
  const look = useCallback(() => {
    if (scroller.current && box.current) ask.current(meetsOf(scroller.current, box.current))
  }, [])
  // Opened at a message: it is put at the view's middle (otherwise the scroller opened at its end).
  useLayoutEffect(() => {
    const m = marked.current
    m.mount = true
    perfMark('chat:mount')
    if (at !== undefined && items.some(x => x.id === at)) {
      scrollToMessage(at, { align: 'center' })
      m.at = true
      perfMark('chat:at')
    } else {
      m.bottom = true
      perfMark('chat:bottom')
    }
    // Once, when the list is first drawn.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])
  // A written row can replace a draft without changing the box's children or size. Look
  // after the scroller's mutation observer has kept its place when rows were added above.
  useLayoutEffect(() => {
    queueMicrotask(look)
  }, [held, items, look])
  useLayoutEffect(() => {
    // In the next frame: a page dropped in the observer's own call would change the size it tells of.
    let next = 0
    const sized = new ResizeObserver(() => {
      cancelAnimationFrame(next)
      next = requestAnimationFrame(look)
    })
    sized.observe(scroller.current!)
    sized.observe(box.current!)
    return () => {
      sized.disconnect()
      cancelAnimationFrame(next)
    }
  }, [look])
  useLayoutEffect(() => {
    const was = given.current
    given.current = items
    const m = marked.current
    if (!m.at && at !== undefined && items.some(x => x.id === at)) {
      m.at = true
      perfMark('chat:at')
    }
    const first = was[0]
    if (first !== undefined && items.findIndex(x => x.id === first.id) > 0) perfMark('chat:older')
  })
  return (
    <MessageScroller className="flex-1" data-conversation-list="" data-count={messages.length} data-first={messages[0]?.id} data-last={messages.at(-1)?.id} data-end={held.end ? '' : undefined}>
      <MessageScrollerViewport ref={scroller} data-scroller="" aria-label={t('list')} onScroll={look}>
        <MessageScrollerContent ref={box} className="gap-0" data-rows="">
          {items.map(m => isFold(m) ? (
            <MessageScrollerItem key={m.id} messageId={m.id} data-row={m.id} className="[content-visibility:visible]">
              {/* One height whatever it counts: nothing moves when a message joins it. */}
              <button
                type="button" className="block h-7 w-full truncate px-4 text-left text-xs text-ink-2 hover:text-ink hover:underline" data-folded={m.folded.length} title={t('foldedTip')}
                onClick={() => {
                  // The line goes: the keyboard stays in the list.
                  scroller.current?.focus({ preventScroll: true })
                  unfold(m)
                }}
              >
                {t(m.more ? 'foldedMore' : 'folded', { count: m.folded.length })}
              </button>
            </MessageScrollerItem>
          ) : (
            <MessageScrollerItem key={keys.get(m.id)} messageId={m.id} data-row={m.id} className="[content-visibility:visible]">
              <Row m={m} at={m.id === at} />
            </MessageScrollerItem>
          ))}
        </MessageScrollerContent>
      </MessageScrollerViewport>
      {/* Away from the newest: the way back to it, marked once something came (nothing knows how many). */}
      {!held.end && (
        <Button size="sm" variant="secondary" className="absolute right-4 bottom-3 shadow-sm" data-to-newest="" data-heard={heard ? '' : undefined} aria-label={heard ? t('toNewestHeard') : undefined} onClick={toNewest}>
          {t('toNewest')}
          {heard && <span className="size-1.5 rounded-full bg-primary" aria-hidden />}
        </Button>
      )}
    </MessageScroller>
  )
}

/**
 * The keys of the rows, by their messages' ids; `was` those drawn last. A row keeps its key as long
 * as it is drawn, so the reader's place in it is never lost. A message sent from here is one row
 * from its draft on: the written one takes the key of the row drawn for it, once that is gone.
 * Another window's answer to a question, under the same draft, is a row of its own.
 */
function keysOf(messages: readonly Message[], was: ReadonlyMap<string, string>): ReadonlyMap<string, string> {
  const ids = new Set(messages.map(m => m.id))
  const keys = new Map(messages.flatMap(m => (was.has(m.id) ? [[m.id, was.get(m.id)!]] : [])))
  const used = new Set(keys.values())
  for (const { id, draft } of messages) {
    if (keys.has(id)) continue
    const from = draft === null ? id : pendingId(draft)
    let key = (!ids.has(from) && was.get(from)) || id
    while (used.has(key)) key += '+'
    keys.set(id, key)
    used.add(key)
  }
  return keys
}

/** The rows (indexes among the rows in `box`) that hold an end of the selection. */
function guarded(box: HTMLElement): number[] {
  const s = document.getSelection()
  if (s === null || s.isCollapsed) return []
  const rows = rowsOf(box)
  return [s.anchorNode, s.focusNode].map(n => rows.findIndex(r => n !== null && r.contains(n))).filter(k => k >= 0)
}
