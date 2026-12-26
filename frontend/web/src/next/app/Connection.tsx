// The strip at the page's foot (page.md 11, 21.2): one line, one height, always there, so that
// nothing moves when it has something to say: "connected"; while the stream is lost, that what
// is shown may be old, with the time the last update was received, not that of the loss (its
// first event when it is back makes every view read again); a pause (machines.md 7.3). What is
// cut is whole in its hint.
//
// The page's stop (build.ts): once the service is another build, the strip says so, with the
// control that loads the page again. The page never does that on its own.
import { useSyncExternalStore } from 'react'
import { cn } from '@/lib/utils'
import { visible } from '@/content/visible'
import { Tip } from '@/ui/Tip'
import { STOP, type Stop } from '../api/build'
import { reasonText } from '../api/text'
import type { Older } from '../api/wire'
import { useConnection } from '../api/useLive'
import { Placed } from './Placed'
import { useAppText } from './text'

export function ConnectionStrip({ older, stop = STOP, reload = () => window.location.reload() }: { older?: Older | null; stop?: Stop; reload?: () => void }) {
  const { t, when } = useAppText()
  const c = useConnection()
  const stopped = useSyncExternalStore(stop.subscribe, () => stop.stopped)
  // Which goes first: another build, then a lost stream, then a pause.
  const [state, text] = stopped
    ? ['updated', t('updated')]
    : c.connected === false
      ? ['lost', c.lastChange !== null ? t('lostUpdated', { time: when(c.lastChange) }) : t('lost')]
      : older
        ? ['older', visible(reasonText(older))]
        : c.connected
          ? ['connected', t('connected')]
          : ['connecting', '']
  const quiet = state === 'connected' || state === 'connecting'
  return (
    <div className={cn('flex h-8 flex-none items-center gap-3 border-t px-4 text-xs', quiet ? 'border-line text-ink-2' : 'border-transparent bg-hold-bg text-hold-ink')} data-connection={state}>
      <p role="status" className="flex min-w-0 flex-1">
        <Tip text={quiet ? null : text}>
          <span tabIndex={quiet ? -1 : 0} className="min-w-0 truncate">{text}</span>
        </Tip>
      </p>
      <Placed name="reload" offered={stopped} target={null} onAct={reload} className="flex-none">
        {t('reload')}
      </Placed>
    </div>
  )
}
