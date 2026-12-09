// A conversation's list (page.md 3.4, 21.4's P2a): its messages, windowed (chat.md 9), opened
// at the newest and aligned to the bottom, or around the message the address jumps to (3.3);
// near the top it pages up, near the bottom of a list that does not reach the newest it goes
// on, and a list that reaches the newest catches up by the reader (reads.ts). Messages are
// drawn plain: what a message shows beyond its author, time and text (its state line, its
// thread, its chips) is P2b's.
//
// The page's marks (perf.md 5, `?perf=1`): `chat:mount` when the list first draws messages,
// `chat:bottom` when it is first aligned to the bottom, `chat:at` when the message jumped to is
// drawn, `chat:older` when an older page is drawn above.
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { Virtuoso, type ListItem, type VirtuosoHandle } from 'react-virtuoso'
import { cn } from '@/lib/utils'
import { contentLang } from '@/i18n'
import * as calls from '../api/calls'
import type { Reader } from '../api/live'
import type { Message } from '../api/types'
import { useLiveContext } from '../api/useLive'
import { FailedRead, isNotHere, NotHere, Placeholder } from '../app/frames'
import { perfMark } from '../app/perf'
import { PICKED } from '../app/roles'
import type { Held } from './list'
import { Reads } from './reads'
import { useChatText } from './text'

/** How near either end of the list a drawn row reads the next page that way. */
const NEAR = 10

/** The keys that scroll a list that has the focus. */
const SCROLLING_KEYS = new Set(['ArrowUp', 'ArrowDown', 'PageUp', 'PageDown', 'Home', 'End', ' '])

/** The place whose channel is shown: a project's, or an intent's. */
export interface ChannelOf {
  project: string
  intent?: string
}

/** The list of `of`'s channel, opened around `at` when the address names a message. */
export function Channel({ of, at }: { of: ChannelOf; at?: string }) {
  const live = useLiveContext()
  const [shown, setShown] = useState<{ held?: Held; error?: unknown; made?: number }>({})
  const reads = useRef<Reads | null>(null)
  const reader = useRef<Reader | null>(null)
  useEffect(() => {
    let alive = true
    const conversation: calls.Conversation = of.intent ? { channel: 'intent', id: of.intent } : { channel: 'project', id: of.project }
    const r = new Reads(
      { read: way => calls.chat(conversation, way), again: () => reader.current?.poke() },
      at,
      (held, error, made) => alive && setShown({ held, error, made }),
    )
    reads.current = r
    reader.current = live.open({ kinds: ['chat'], read: life => r.read(life) })
    return () => {
      alive = false
      r.close()
      live.closeView(reader.current!)
      reader.current = null
    }
  }, [live, of.project, of.intent, at])
  const { held, error, made } = shown
  if (held === undefined) {
    if (error === undefined) return <Placeholder />
    return isNotHere(error) ? <NotHere /> : <FailedRead error={error} retry={() => reader.current?.poke()} />
  }
  // A list read anew (from the newest, after a position was refused) is drawn anew.
  return <List key={made} held={held} at={at} older={first => void reads.current?.older(first)} onward={last => void reads.current?.onward(last)} />
}

function List({ held, at, older, onward }: { held: Held; at?: string; older: (first: string) => void; onward: (last: string) => void }) {
  const { t } = useChatText()
  // The marks of the list's opening and of each older page drawn (perf.md 5).
  const marked = useRef({ mount: false, bottom: false, at: false, older: false })
  // Rows put above the list come with their heights. They are drawn first, hidden, inside the
  // list's scroller above its rows (`Measure`: the same layout, so the same width, fractions
  // and scrollbar included), and measured; then given to the virtual list (`heightEstimates`)
  // while its first index is still the old one, and only then put above by a lower first
  // index, which takes them (patches/README.md). So nothing in the view moves when they are
  // drawn, and the list moves the view by their sum alone, whoever else moves it. They are
  // drawn hidden and measured once: once their heights exist, they are not drawn there again.
  const given = useRef(held)
  const [above, setAbove] = useState<{ of: Held; heights: number[]; put: boolean }>()
  const known = above?.of === held ? above : undefined
  const coming = held.first < given.current.first && !known?.put ? held.items.slice(0, given.current.first - held.first) : []
  const shown = coming.length > 0 ? given.current : held
  const took = useCallback((of: Held, heights: number[]) => {
    marked.current.older = true
    setAbove(a => (a?.of === of ? a : { of, heights, put: false }))
  }, [])
  const items = shown.items
  // Rows that come at the bottom of a list that reached the newest before they came are new
  // messages; any other are a page read on.
  const news = given.current.end && shown.end
  const jumped = at === undefined ? -1 : items.findIndex(m => m.id === at)
  // The list holds the place it was put (page.md 3.3, 3.4): its bottom, or the message jumped
  // to. Whenever its rows or its view change size (rows that came, rows measured, however late)
  // it is put there again: at its real bottom (the scroller's own height, not the virtual list's
  // estimate of it), or with the message in the middle (the virtual list's own scroll to it,
  // by the sizes measured by then). Opened at the newest it holds its bottom; opened at a
  // message, that message. The reader moving the view lets go, and that is read from the
  // reader's input alone: a move of the view away from its place is the reader's when it
  // follows a turn of the wheel or a touch moving on the list, or a key in the list, until that
  // move or the list put at its place again; or while a pointer is held on it (its bar). Any
  // other move is the page's or the virtual list's and lets nothing go. The view at the bottom
  // of a list that reaches the newest takes its bottom again. A page read
  // on below a list that did not reach the newest lets go of a bottom: following it would draw
  // its last rows and read on again, down to the newest, without the reader.
  const place = useRef<'bottom' | 'message' | null>(jumped < 0 ? 'bottom' : 'message')
  const reaches = useRef(news)
  const index = useRef(jumped)
  const virtuoso = useRef<VirtuosoHandle>(null)
  const [scroller, setScroller] = useState<HTMLElement | null>(null)
  useLayoutEffect(() => {
    given.current = shown
    if (coming.length > 0 && known && !known.put) setAbove({ ...known, put: true })
    reaches.current = news
    index.current = jumped
    if (!news && place.current === 'bottom') place.current = null
  })
  useEffect(() => {
    if (!scroller) return
    let moved = false
    let held = false
    const input = () => (moved = true)
    const key = (e: KeyboardEvent) => {
      if (SCROLLING_KEYS.has(e.key)) moved = true
    }
    const down = () => (held = true)
    const up = () => (held = false)
    const scrolled = () => {
      if (scroller.scrollHeight - scroller.clientHeight - scroller.scrollTop <= 1 && reaches.current) place.current = 'bottom'
      else if (moved || held) {
        place.current = null
        moved = false
      }
    }
    const sized = new ResizeObserver(() => {
      if (place.current === null) return
      moved = false
      if (place.current === 'bottom') scroller.scrollTop = scroller.scrollHeight
      else if (index.current >= 0) virtuoso.current?.scrollToIndex({ index: index.current, align: 'center' })
    })
    // The rows' box by its border: rows not drawn yet are the virtual list's padding.
    sized.observe(scroller)
    const rows = scroller.querySelector('[data-testid="virtuoso-item-list"]')
    if (rows) sized.observe(rows, { box: 'border-box' })
    scroller.addEventListener('scroll', scrolled, { passive: true })
    scroller.addEventListener('wheel', input, { passive: true })
    scroller.addEventListener('touchmove', input, { passive: true })
    scroller.addEventListener('keydown', key)
    scroller.addEventListener('pointerdown', down)
    window.addEventListener('pointerup', up)
    window.addEventListener('pointercancel', up)
    return () => {
      sized.disconnect()
      scroller.removeEventListener('scroll', scrolled)
      scroller.removeEventListener('wheel', input)
      scroller.removeEventListener('touchmove', input)
      scroller.removeEventListener('keydown', key)
      scroller.removeEventListener('pointerdown', down)
      window.removeEventListener('pointerup', up)
      window.removeEventListener('pointercancel', up)
    }
  }, [scroller])
  if (items.length === 0) {
    return (
      <p className="px-4 py-6 text-sm text-ink-2" data-conversation-list="" data-count={0}>
        {t('empty')}
      </p>
    )
  }
  const rendered = (drawn: ListItem<Message>[]) => {
    const m = marked.current
    if (drawn.length === 0) return
    // A page is read when the list draws a row within NEAR of either of its ends: older at the
    // top; newer at the bottom of a list that does not reach the newest (the reads ignore the
    // ask when there is nothing that way or a read of it is on its way). Not by the list's own
    // startReached and endReached, which wait 200 ms after scrolling.
    // The ask names the list drawn: one drawn before the last page came asks for nothing.
    if ((drawn[0]!.originalIndex ?? NEAR) < NEAR) older(items[0]!.id)
    if ((drawn[drawn.length - 1]!.originalIndex ?? 0) >= items.length - NEAR) onward(items[items.length - 1]!.id)
    if (!m.mount) {
      m.mount = true
      perfMark('chat:mount')
    }
    if (!m.at && at !== undefined && drawn.some(i => i.data?.id === at)) {
      m.at = true
      perfMark('chat:at')
    }
    if (m.older) {
      m.older = false
      perfMark('chat:older')
    }
  }
  return (
    <div className="relative min-h-0 flex-1" data-conversation-list="" data-count={items.length} data-first={items[0]!.id} data-last={items[items.length - 1]!.id} data-end={shown.end ? '' : undefined} role="log" aria-label={t('list')}>
      <Virtuoso
        ref={virtuoso}
        style={{ height: '100%' }}
        data={items}
        firstItemIndex={shown.first}
        heightEstimates={known?.heights}
        components={{ Header: Measure }}
        context={{ of: held, coming: known ? [] : coming, at, took }}
        initialTopMostItemIndex={jumped >= 0 ? { index: jumped, align: 'center' } : { index: items.length - 1, align: 'end' }}
        alignToBottom
        // A row's height before it is measured: given, the list skips its probe drawing (measured
        // on `small`: data to aligned at the bottom about 116 ms without it, 66 ms with it).
        defaultItemHeight={64}
        computeItemKey={(_, m) => m.id}
        scrollerRef={e => setScroller(e instanceof HTMLElement ? e : null)}
        itemsRendered={rendered}
        atBottomStateChange={bottom => {
          if (bottom && !marked.current.bottom) {
            marked.current.bottom = true
            perfMark('chat:bottom')
          }
        }}
        itemContent={(_, m) => <Row m={m} at={m.id === at} />}
      />
    </div>
  )
}

/** The rows coming above, drawn hidden at the top of the list's scroller, measured, and told. */
function Measure({ context: { of, coming, at, took } }: { context: { of: Held; coming: Message[]; at?: string; took: (of: Held, heights: number[]) => void } }) {
  const box = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    // Rounded as the virtual list rounds what it measures.
    if (coming.length > 0 && box.current) took(of, [...box.current.children].map(r => Math.round(r.getBoundingClientRect().height)))
  })
  if (coming.length === 0) return null
  return (
    <div ref={box} className="invisible h-0 overflow-hidden" aria-hidden>
      {coming.map(m => (
        <Row key={m.id} m={m} at={m.id === at} />
      ))}
    </div>
  )
}

/** A message, plain: its author, its time, its text. */
function Row({ m, at }: { m: Message; at: boolean }) {
  const { t, date } = useChatText()
  const who = m.author.kind === 'user' ? t('you') : m.author.kind === 'system' ? t('workriver') : m.author.agent
  return (
    <div className={cn('px-4 py-2', at && PICKED)} data-message={m.id} data-at={at ? '' : undefined}>
      <div className="flex items-baseline gap-2 text-xs text-ink-2">
        <b className={cn('font-[600] text-ink', m.author.kind === 'agent' && 'font-mono')}>{who}</b>
        <span>{date(m.created_at)}</span>
      </div>
      <p className="text-sm break-words whitespace-pre-wrap" lang={contentLang(m.text)}>
        {m.text}
      </p>
    </div>
  )
}
