// The waiting list (page.md 5.3, the user, 2026-12-02), at the top of an agent's output: folded
// to its count, read while open. Everything that waits for the agent, in the order its sidecar
// takes it in; each row its kind, who sent it, its first line (a message's opens it in the
// conversation) and how long it has waited; no place number (the user, 2026-12-09). Its one
// action: "take back", on a waiting message the user wrote (W25), as the service says of each
// row: offered, asked, or come too late. The list scrolls within a bounded height, so the
// output keeps its room.
import { ChevronDown, ChevronRight } from 'lucide-react'
import { visible } from '@/content/visible'
import { Button } from '@/ui/primitives/button'
import { useAct } from '../../api/act'
import * as calls from '../../api/calls'
import type { Agent, WaitingItem } from '../../api/wire'
import { useLive } from '../../api/useLive'
import { FailedRead, Placeholder, RefusalLine } from '../../app/frames'
import { useOpening } from '../../app/openMessage'
import { useMinute } from '../../lib/clock'
import { waitingCount, type NameOf } from '../line'
import { useAgentsText, useNotice, useSince } from '../text'

export function Waiting({ agent, open, onOpen, nameOf, onMessage }: { agent: Agent; open: boolean; onOpen: (open: boolean) => void; nameOf: NameOf; onMessage: (m: string) => Promise<void> }) {
  const { t } = useAgentsText()
  const count = waitingCount(agent)
  const list = useLive(open ? `waiting:${agent.id}` : null, ['deliveries'], () => calls.waiting(agent.id))
  // How long each has waited is counted on the page's one clock, while the list is open.
  useMinute(open)
  if (count === 0 && !open) return null
  return (
    <div className="flex-none border-b border-line px-4 py-1.5" data-waiting-list="">
      <button type="button" className="flex items-center gap-1 text-xs text-ink-2 hover:text-ink" aria-expanded={open} onClick={() => onOpen(!open)}>
        {open ? <ChevronDown aria-hidden size={12} /> : <ChevronRight aria-hidden size={12} />}
        {t('waiting', { count })}
      </button>
      {open &&
        (list.error !== undefined && list.data === undefined ? (
          <FailedRead error={list.error} retry={list.retry} />
        ) : list.data === undefined ? (
          <Placeholder rows={1} />
        ) : (
          <ul className="mt-1 flex max-h-[30vh] flex-col gap-0.5 overflow-y-auto">
            {list.data.map(w => (
              <Row key={`${w.kind}:${w.id}`} w={w} nameOf={nameOf} onMessage={onMessage} />
            ))}
          </ul>
        ))}
    </div>
  )
}

function Row({ w, nameOf, onMessage }: { w: WaitingItem; nameOf: NameOf; onMessage: (m: string) => Promise<void> }) {
  const { t } = useAgentsText()
  const since = useSince()
  const take = useAct()
  const opening = useOpening(onMessage)
  const who = w.sender === 'human' ? t('wait.you') : w.sender === 'workriver' ? t('wait.workriver') : nameOf(w.sender)
  const notice = useNotice()
  const text = w.notice ? notice(w.notice, nameOf) : (w.first_line ?? '')
  return (
    <li className="flex flex-col text-xs" data-wait={w.kind} data-wait-of={w.id} data-state={w.state}>
      <span className="flex items-baseline gap-2">
        <span className="text-ink-2">{t(`wait.kind.${w.kind}` as never)}</span>
        <span className="font-[600]">{visible(who)}</span>
        {w.message ? (
          <button type="button" className="min-w-0 truncate text-left underline decoration-dotted underline-offset-2" onClick={() => opening.open(w.message!)}>
            {visible(text)}
          </button>
        ) : (
          <span className="min-w-0 truncate">{visible(text)}</span>
        )}
        <span className="ml-auto flex-none text-ink-2">{t('wait.for', { time: since(Date.parse(w.created_at)) })}</span>
        {w.take_back === 'offered' ? (
          <Button variant="outline" size="xs" disabled={take.busy} onClick={() => void take.run(() => calls.takeBack(w.id))} data-act="takeBack">
            {t('acts.takeBack')}
          </Button>
        ) : w.take_back ? (
          <span className="flex-none text-ink-2" data-take-back={w.take_back}>
            {t(`wait.takeBack.${w.take_back}`)}
          </span>
        ) : null}
      </span>
      {opening.refused !== null && <RefusalLine error={opening.refused} />}
      {take.error !== null && <RefusalLine error={take.error} />}
    </li>
  )
}
