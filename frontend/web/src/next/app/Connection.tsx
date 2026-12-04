// The connection's bar (page.md 21.2 item 2): while the stream is lost, what is shown stays and
// a thin bar says so, with the time of the last change seen. It goes when the stream is back,
// whose first event makes every view read again.
import { useConnection } from '../api/useLive'
import { useAppText } from './text'

export function ConnectionBar() {
  const { t, when } = useAppText()
  const c = useConnection()
  if (c.connected !== false) return null
  return (
    <div role="status" className="flex flex-none items-center justify-center gap-2 bg-hold-bg px-4 py-1 text-xs text-hold-ink" data-connection="lost">
      {c.lastChange !== null ? t('lostSince', { time: when(c.lastChange) }) : t('lost')}
    </div>
  )
}
