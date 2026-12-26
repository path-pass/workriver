// The connection's bar (page.md 21.2 item 2): while the stream is lost, what is shown stays and
// a thin bar says so, with the time the last update was received, not that of the loss. It goes
// when the stream is back, whose first event makes every view read again. A pause (machines.md
// 7.3) takes the same line.
//
// The page's stop (build.ts): once the service is another build, one fixed line says so, with
// the control that loads the page again. The page never does that on its own.
import { useSyncExternalStore } from 'react'
import { visible } from '@/content/visible'
import { Button } from '@/ui/primitives/button'
import { STOP, type Stop } from '../api/build'
import { reasonText } from '../api/text'
import type { Older } from '../api/wire'
import { useConnection } from '../api/useLive'
import { useAppText } from './text'

export function ConnectionBar({ older, stop = STOP, reload = () => window.location.reload() }: { older?: Older | null; stop?: Stop; reload?: () => void }) {
  const { t, when } = useAppText()
  const c = useConnection()
  const stopped = useSyncExternalStore(stop.subscribe, () => stop.stopped)
  if (stopped)
    return (
      <div role="alert" className="flex flex-none items-center justify-center gap-3 bg-hold-bg px-4 py-1 text-xs text-hold-ink" data-connection="updated">
        {t('updated')}
        <Button size="xs" variant="outline" onClick={reload} data-reload="">
          {t('reload')}
        </Button>
      </div>
    )
  const pause = c.connected === false ? null : older
  if (!pause && c.connected !== false) return null
  return (
    <div role="status" className="flex flex-none items-center justify-center gap-2 bg-hold-bg px-4 py-1 text-xs wrap-anywhere text-hold-ink" data-connection={pause ? 'older' : 'lost'}>
      {pause ? visible(reasonText(pause)) : c.lastChange !== null ? t('lostUpdated', { time: when(c.lastChange) }) : t('lost')}
    </div>
  )
}
