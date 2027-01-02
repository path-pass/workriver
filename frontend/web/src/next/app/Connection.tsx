// The strip at the page's foot (page.md 11, 21.2): one line, one height, always there, so that
// nothing moves when it has something to say: "connected"; while the stream is lost, that what
// is shown may be old, with the time the last update was received, not that of the loss (its
// first event when it is back makes every view read again); that something shown could not be read
// again, with "try again" (live.ts); a pause (machines.md 7.3). What is cut is whole in its hint.
//
// **It takes nothing from who is writing.** With a dialog open it is still read and pressed: the
// veil ends above it (next.css), and a press on it is not one outside the dialog, which would
// close it (Radix's `Branch`, as its toasts are). A press leaves the focus where it was.
//
// **What can still be taken back** (`children`) has a place of its own beside it; on a narrow screen
// one under the other, and only a second one makes the strip higher.
//
// The page's stop (build.ts): once the service is another build, the strip says so, with the
// control that loads the page again. The page never does that on its own.
import { DismissableLayer } from 'radix-ui/internal'
import { useSyncExternalStore, type ReactNode } from 'react'
import { cn } from '@/lib/utils'
import { visible } from '@/content/visible'
import { Tip } from '@/ui/Tip'
import { STOP, type Stop } from '../api/build'
import { reasonText } from '../api/text'
import type { Older } from '../api/wire'
import { useConnection, useFailure, useLiveContext } from '../api/useLive'
import { useRefusalWords } from './frames'
import { Placed } from './Placed'
import { useAppText } from './text'

export function ConnectionStrip({ older, stop = STOP, reload = () => window.location.reload(), children }: { older?: Older | null; stop?: Stop; reload?: () => void; children?: ReactNode }) {
  const { t, when } = useAppText()
  const live = useLiveContext()
  const c = useConnection()
  const failure = useFailure()
  const words = useRefusalWords()
  const stopped = useSyncExternalStore(stop.subscribe, () => stop.stopped)
  // Which goes first: another build, then a lost stream, then a failed read, then a pause.
  const [state, text] = stopped
    ? ['updated', t('updated')]
    : c.connected === false
      ? ['lost', c.lastChange !== null ? t('lostUpdated', { time: when(c.lastChange) }) : t('lost')]
      : failure !== undefined
        ? ['failed', t('notReadAgain', { words: words(failure) })]
        : older
          ? ['older', visible(reasonText(older))]
          : c.connected
            ? ['connected', t('connected')]
            : ['connecting', '']
  const quiet = state === 'connected' || state === 'connecting'
  return (
    <DismissableLayer.Branch
      className={cn('pointer-events-auto flex min-h-8 flex-none items-center gap-3 border-t px-4 text-xs', quiet ? 'border-line text-ink-2' : 'border-transparent bg-hold-bg text-hold-ink')}
      onMouseDown={e => e.preventDefault()}
      data-connection={state}
    >
      <p role="status" className="flex min-w-16 flex-1">
        <Tip text={quiet ? null : text}>
          <span tabIndex={quiet ? -1 : 0} className="min-w-0 truncate">{text}</span>
        </Tip>
      </p>
      {children}
      <Placed name="tryAgain" offered={state === 'failed'} target={null} onAct={() => live.readAgain()} className="flex-none">
        {t('tryAgain')}
      </Placed>
      <Placed name="reload" offered={stopped} target={null} onAct={reload} className="flex-none">
        {t('reload')}
      </Placed>
    </DismissableLayer.Branch>
  )
}
