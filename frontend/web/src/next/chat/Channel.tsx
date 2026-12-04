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
import { useEffect, useRef, useState } from 'react'
import { Virtuoso, type ListItem, type VirtuosoHandle } from 'react-virtuoso'
import { cn } from '@/lib/utils'
import { contentLang } from '@/i18n'
import * as calls from '../api/calls'
import type { Reader } from '../api/live'
import type { Message } from '../api/types'
import { useHub } from '../api/useLive'
import { FailedRead, isNotHere, NotHere, Placeholder } from '../app/frames'
import { perfMark } from '../app/perf'
import { PICKED } from '../app/roles'
import type { Held } from './list'
import { Reads } from './reads'
import { scrolling, type Scrolling } from './scrolling'
import { useChatText } from './text'

/** How near either end of the list a drawn row reads the next page that way. */
const NEAR = 10

/** The place whose channel is shown: a project's, or an intent's. */
export interface ChannelOf {
  project: string
  intent?: string
}

/** The list of `of`'s channel, opened around `at` when the address names a message. */
export function Channel({ of, at }: { of: ChannelOf; at?: string }) {
  const hub = useHub()
  const [shown, setShown] = useState<{ held?: Held; error?: unknown; made?: number }>({})
  const reads = useRef<Reads | null>(null)
  const reader = useRef<Reader | null>(null)
  useEffect(() => {
    let live = true
    const conversation: calls.Conversation = of.intent ? { channel: 'intent', id: of.intent } : { channel: 'project', id: of.project }
    const r = new Reads(
      { read: way => calls.chat(conversation, way), reload: () => window.location.reload(), again: () => reader.current?.poke() },
      at,
      (held, error, made) => live && setShown({ held, error, made }),
    )
    reads.current = r
    reader.current = hub.open({ kinds: ['chat'], place: of.intent ? { project: of.project, intent: of.intent } : { project: of.project }, read: life => r.read(life) })
    return () => {
      live = false
      r.close()
      hub.closeView(reader.current!)
      reader.current = null
    }
  }, [hub, of.project, of.intent, at])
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
  const marked = useRef({ mount: false, bottom: false, at: false, top: held.first, older: false })
  const scroller = useRef<HTMLElement | null>(null)
  const virtuoso = useRef<VirtuosoHandle>(null)
  // Who moves the view: the list or the reader (scrolling.ts).
  const watch = useRef<Scrolling | null>(null)
  useEffect(() => () => watch.current?.stop(), [])
  // The row at the top of the view when rows came above, and where it was.
  const anchor = useRef<{ id: string; top: number } | null>(null)
  // An older page came above (the first index went down): its mark is the next drawing's, and
  // the row at the top of the view is held where it is, read before the list draws the page.
  if (held.first < marked.current.top) {
    marked.current.top = held.first
    marked.current.older = true
    anchor.current = scroller.current && topRow(scroller.current)
  }
  if (held.items.length === 0) {
    return (
      <p className="px-4 py-6 text-sm text-ink-2" data-conversation-list="" data-count={0}>
        {t('empty')}
      </p>
    )
  }
  const jumped = at === undefined ? -1 : held.items.findIndex(m => m.id === at)
  const rendered = (items: ListItem<Message>[]) => {
    const m = marked.current
    if (items.length === 0) return
    // A page is read when the list draws a row within NEAR of either of its ends: older at the
    // top; newer at the bottom of a list that does not reach the newest (the reads ignore the
    // ask when there is nothing that way or a read of it is on its way). Not by the list's own
    // startReached and endReached, which wait 200 ms after scrolling.
    // The ask names the list drawn: one drawn before the last page came asks for nothing.
    if ((items[0]!.originalIndex ?? NEAR) < NEAR) older(held.items[0]!.id)
    if ((items[items.length - 1]!.originalIndex ?? 0) >= held.items.length - NEAR) onward(held.items[held.items.length - 1]!.id)
    if (!m.mount) {
      m.mount = true
      perfMark('chat:mount')
    }
    if (!m.at && at !== undefined && items.some(i => i.data?.id === at)) {
      m.at = true
      perfMark('chat:at')
    }
    if (m.older) {
      m.older = false
      perfMark('chat:older')
      // The row that was at the top of the view goes back there, by the list's own scroll to an
      // index: it measures the rows that came above and scrolls again until they stop changing.
      // Never while the reader moves the view (scrolling.ts): then the list's own correction
      // holds it (it works only while one scrolls up; a list put at its top, by a drag or a
      // jump, is scrolled down by the list itself, by the page it put above).
      const a = anchor.current
      const index = a ? held.items.findIndex(x => x.id === a.id) : -1
      if (a && index >= 0) watch.current?.restore(() => virtuoso.current?.scrollToIndex({ index, align: 'start', offset: -a.top }))
    }
  }
  return (
    <div className="min-h-0 flex-1" data-conversation-list="" data-count={held.items.length} data-first={held.items[0]!.id} data-last={held.items[held.items.length - 1]!.id} data-end={held.end ? '' : undefined} role="log" aria-label={t('list')}>
      <Virtuoso
        ref={virtuoso}
        style={{ height: '100%' }}
        scrollerRef={e => {
          const el = e instanceof HTMLElement ? e : null
          if (el === scroller.current) return
          watch.current?.stop()
          scroller.current = el
          watch.current = el && scrolling(el)
        }}
        data={held.items}
        firstItemIndex={held.first}
        initialTopMostItemIndex={jumped >= 0 ? { index: jumped, align: 'center' } : { index: held.items.length - 1, align: 'end' }}
        alignToBottom
        // A row's height before it is measured: given, the list skips its probe drawing (measured
        // on `small`: data to aligned at the bottom about 116 ms without it, 66 ms with it).
        defaultItemHeight={64}
        computeItemKey={(_, m) => m.id}
        // A list at its bottom stays there as messages come; one scrolled up stays where it is.
        followOutput={atBottom => (atBottom ? 'auto' : false)}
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

/** The first message drawn in the view of `scroller`, and its distance from the view's top. */
function topRow(scroller: HTMLElement): { id: string; top: number } | null {
  const box = scroller.getBoundingClientRect().top
  for (const r of scroller.querySelectorAll<HTMLElement>('[data-message]')) {
    const b = r.getBoundingClientRect()
    if (b.bottom > box) return { id: r.dataset.message!, top: b.top - box }
  }
  return null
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
