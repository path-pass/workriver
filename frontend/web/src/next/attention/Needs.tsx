// "Needs you" (page.md 7.2): the present page's list, in its groups (Inbox.tsx), of what the page
// reads once (shared.ts). A plain list: bounded by what waits, it holds no place. Its order is kept
// above the columns (app/order.ts). While open it changes only by the reader's act (lib/kept.ts):
// what arrives waits behind "N new".
import { useContext, useLayoutEffect, useState } from 'react'
import { FailedRead, Placeholder } from '../app/frames'
import { OrderContext } from '../app/order'
import { InboxList } from './Inbox'
import { useNeeds, type AllNeeds } from './shared'
import { useAttentionText } from './text'

export function Needs() {
  const read = useNeeds()
  const { again } = useContext(OrderContext)!
  // Shown is opened.
  useLayoutEffect(again, [again])
  if (read.data === undefined) return read.error !== undefined ? <FailedRead error={read.error} retry={read.retry} /> : <Placeholder />
  return <List n={read.data} />
}

function List({ n }: { n: AllNeeds }) {
  const { t } = useAttentionText()
  // A settled row's project may be in no later read.
  const [titles, keep] = useState(n.project_titles)
  if (Object.entries(n.project_titles).some(([id, title]) => titles[id] !== title)) keep({ ...titles, ...n.project_titles })
  const { shown, came, again, settle } = useContext(OrderContext)!
  if (shown.length + came === 0) return <p className="px-4 py-6 text-sm text-ink-2">{t('nothing')}</p>
  return (
    <div className="sidepane min-h-0 flex-1 overflow-y-auto px-2 py-3" data-needs="">
      {/* The "N new" line's place, there from the opening, at zero too: a row that arrives or
          leaves moves none of the rows below it. */}
      <div className="mb-2 flex h-5 items-center px-2.5" data-fresh-place="">
        {came > 0 && (
          <button type="button" className="text-xs text-ink underline underline-offset-2" data-fresh="" onClick={again}>
            {t('fresh', { count: came })}
          </button>
        )}
      </div>
      <InboxList rows={shown} titles={titles} names={n.names} read={settle} />
    </div>
  )
}
