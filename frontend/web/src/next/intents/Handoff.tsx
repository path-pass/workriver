// A handoff in the middle (page.md 5.1): a closed line's on its strip under the key, a finished
// team's under the intent's goal. Its message is to the manager, so it is folded in the
// conversation; here is its text, cut, with "Show more". A message does not change: no kind of notice.
import { useMemo } from 'react'
import * as calls from '../api/calls'
import { useLive } from '../api/useLive'
import { FailedRead } from '../app/frames'
import { RefsContext, type Lookup } from '../chat/refs'
import { Prose } from './detail/Prose'
import { useIntentText } from './text'

export function Handoff({ project, message, of }: { project: string; message: string; of: 'line' | 'team' }) {
  const { t } = useIntentText()
  const read = useLive(`handoff:${message}`, [], () => calls.message(message))
  const names = read.data?.names
  const lookup = useMemo<Lookup>(() => ({ project, names, agents: undefined }), [project, names])
  return (
    <div className="max-h-[40%] flex-none overflow-y-auto border-b border-line px-5 py-2 text-xs text-ink-2" data-handoff={of}>
      <b className="font-semibold text-ink">{t(`handoff.${of}`)}</b>
      {read.error !== undefined && <FailedRead error={read.error} retry={read.retry} />}
      {read.data && (
        <RefsContext.Provider value={lookup}>
          <Prose text={read.data.message.text} />
        </RefsContext.Provider>
      )}
    </div>
  )
}
