// "Needs you" (page.md 7.2): the present page's list, in its groups (Inbox.tsx), of what the page
// reads once (shared.ts). A plain list: bounded by what waits, it holds no place. While open it
// changes only by the reader's act (lib/kept.ts): what arrives waits behind "N new".
import { useState } from 'react'
import { FailedRead, Placeholder } from '../app/frames'
import { useOpenMessage } from '../app/openMessage'
import { useKept } from '../lib/kept'
import { InboxList } from './Inbox'
import { inbox } from './select'
import { useNeeds, type AllNeeds } from './shared'
import { useAttentionText } from './text'

export function Needs() {
  const read = useNeeds()
  // Each opening of the list, the first when it is shown, another by its "N new".
  const [opened, setOpened] = useState(0)
  const openMessage = useOpenMessage()
  if (read.data === undefined) return read.error !== undefined ? <FailedRead error={read.error} retry={read.retry} /> : <Placeholder />
  return <Opened key={opened} n={read.data} again={() => setOpened(o => o + 1)} onMessage={openMessage} />
}

/** The list as it was opened (useKept): a new opening (`again`) is a new one, from the read as it is. */
function Opened({ n, again, onMessage }: { n: AllNeeds; again: () => void; onMessage: (message: string) => Promise<void> }) {
  const { t } = useAttentionText()
  const [titles] = useState(n.project_titles)
  // What an agent asks without waiting (8.4) is answered on its card: no row here.
  const rows = useKept(inbox(n).filter(r => r.kind !== 'message' || r.message.record?.kind !== 'question'), r => r.key)
  const held = rows.came.length
  if (rows.shown.length + held === 0) return <p className="px-4 py-6 text-sm text-ink-2">{t('nothing')}</p>
  return (
    <div className="sidepane min-h-0 flex-1 overflow-y-auto px-2 py-3" data-needs="">
      {/* The "N new" line's place, there from the opening, at zero too: a row that arrives or
          leaves moves none of the rows below it. */}
      <div className="mb-2 flex h-5 items-center px-2.5" data-fresh-place="">
        {held > 0 && (
          <button type="button" className="text-xs text-ink underline underline-offset-2" data-fresh="" onClick={again}>
            {t('fresh', { count: held })}
          </button>
        )}
      </div>
      <InboxList rows={rows.shown} titles={titles} names={n.names} read={rows.settle} onMessage={onMessage} />
    </div>
  )
}
