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
import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { Virtuoso, type ListItem } from 'react-virtuoso'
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
  const marked = useRef({ mount: false, bottom: false, at: false, older: false })
  const scroller = useRef<HTMLElement | null>(null)
  // Rows put above the list come with their heights: they are drawn first, hidden, at the
  // list's width (`measure`), and given to the virtual list with the heights they have
  // (`heightEstimates`, which it takes for the rows a lower first index puts above:
  // patches/README.md). So nothing in the view moves when they are drawn, and the list moves
  // the view by their sum alone, whoever else moves it.
  const given = useRef(held)
  const measure = useRef<HTMLDivElement>(null)
  const [above, setAbove] = useState<{ of: Held; heights: number[] }>()
  const coming = held.first < given.current.first && above?.of !== held ? held.items.slice(0, given.current.first - held.first) : []
  const shown = coming.length > 0 ? given.current : held
  useLayoutEffect(() => {
    given.current = shown
    const m = measure.current
    if (coming.length === 0 || !m) return
    m.style.width = `${scroller.current?.clientWidth ?? m.clientWidth}px`
    // Rounded as the virtual list rounds what it measures.
    const heights = [...m.children].map(r => Math.round(r.getBoundingClientRect().height))
    marked.current.older = true
    setAbove({ of: held, heights })
  })
  if (shown.items.length === 0) {
    return (
      <p className="px-4 py-6 text-sm text-ink-2" data-conversation-list="" data-count={0}>
        {t('empty')}
      </p>
    )
  }
  const items = shown.items
  const jumped = at === undefined ? -1 : items.findIndex(m => m.id === at)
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
        style={{ height: '100%' }}
        scrollerRef={e => {
          scroller.current = e instanceof HTMLElement ? e : null
        }}
        data={items}
        firstItemIndex={shown.first}
        heightEstimates={above?.of === shown ? above.heights : undefined}
        initialTopMostItemIndex={jumped >= 0 ? { index: jumped, align: 'center' } : { index: items.length - 1, align: 'end' }}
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
      {coming.length > 0 && (
        <div ref={measure} className="invisible absolute top-0 left-0 h-0 overflow-hidden" aria-hidden>
          {coming.map(m => (
            <Row key={m.id} m={m} at={m.id === at} />
          ))}
        </div>
      )}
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
