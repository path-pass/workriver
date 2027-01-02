// The Talk of a page of one thing (page.md 5.4): the newest message between the user and an agent in
// its thread, "All 5" the rest of them in place, and one line to write in, which says by name who
// gets it: whoever asked. The line is never the form: what is written in it is its own draft, by
// what the page is of, so neither the card's words nor the right column's box write over it.
import { useEffect, useMemo, useState } from 'react'
import * as calls from '../api/calls'
import type { Message } from '../api/messages'
import { useLive } from '../api/useLive'
import { FailedRead } from '../app/frames'
import { useAgents } from '../chat/agents'
import { useSeen } from '../chat/Channel'
import { Composer, type Place } from '../chat/Composer'
import { toUser } from '../chat/fold'
import { ListedRow, PendingContext, SeenContext } from '../chat/Message'
import { OpenBox, OpenBoxContext } from '../chat/openBox'
import { Opened, OpenedContext } from '../chat/opened'
import { useOutboxes, usePending, writtenAs } from '../chat/outbox'
import { RefsContext, type Lookup } from '../chat/refs'
import { Block } from './Page'
import { useAnswerText } from './text'

/** A word of the user's or to them; a card has its own page. */
const between = (m: Message) => m.kind === 'text' && (m.author.kind === 'user' || toUser(m))

/** The thread's messages, back to the newest of those, or to the first of them all. */
async function readBack(place: calls.Conversation, all: boolean) {
  let page = await calls.chat(place)
  const pages = [page]
  while (page.older && (all || !pages.some(p => p.messages.some(between)))) pages.push((page = await calls.chat(place, { before: page.older }, 200)))
  return { rows: pages.flatMap(p => p.messages).sort((a, b) => a.pos - b.pos), names: Object.assign({}, ...pages.map(p => p.names)) as Lookup['names'], more: page.older !== undefined }
}

/** `of`: what its page is of; `at`: its thread; `asker`: the agent that asked, of a gate none; `besides`: the messages the page shows over it; `open`: whether its intent takes messages. */
export function Talk({ of, at, asker, waits, open, besides }: { of: string; at: Place & { root: string }; asker?: string; waits: boolean; open: boolean; besides: (string | undefined)[] }) {
  const { t } = useAnswerText()
  const { project, intent, root } = at
  const [all, setAll] = useState(false)
  // Once asked for, they are read each time: their number never goes back.
  const [asked, setAsked] = useState(false)
  const place = useMemo(() => ({ channel: intent ? 'intent' : 'project', id: intent ?? project, root }) as const, [project, intent, root])
  const live = useLive(`talk:${root}`, ['chat', 'deliveries', 'agents', 'work', 'inputs', 'projects'], () => readBack(place, asked))
  const { retry } = live
  useEffect(() => void (asked && retry()), [asked, retry])
  const agents = useAgents(project, intent)
  const { seen, failed } = useSeen(place)
  const outbox = useOutboxes().of(at)
  const pending = usePending(outbox)
  const pendings = useMemo(() => ({ outbox, get: (draft: string) => pending.find(p => p.draft === draft) }), [outbox, pending])
  // The right column may show another conversation, or none.
  const read = live.data?.rows
  useEffect(() => read && outbox.written(read), [read, outbox, pending])
  const [box] = useState(() => new OpenBox())
  const [opened] = useState(() => new Opened())
  const names = live.data?.names
  const refs = useMemo(() => ({ project, names, agents: agents.byId }), [project, names, agents.byId])
  // At once, whole: nothing comes above the line once it is there.
  if ((!read && live.error === undefined) || (!agents.byId && agents.error === undefined)) return null
  const rows = [...(read ?? []).filter(m => between(m) && !besides.includes(m.id)), ...pending.filter(p => !p.byReceipt && !writtenAs(p, read ?? [])).map(p => p.message)]
  const there = [...(agents.byId?.values() ?? [])].filter(a => a.state !== 'closed')
  const to = there.find(a => a.id === asker) ?? there.find(a => a.role === (intent ? 'teamlead' : 'manager') && (!intent || a.intent === intent))
  return (
    <div data-talk="">
      <Block name={t('talk')} beside={(rows.length > 1 || live.data?.more) && <button type="button" className="underline underline-offset-2 hover:text-ink" aria-expanded={all} onClick={() => (setAll(!all), setAsked(true))}>{t('all', { n: `${rows.length}${live.data?.more ? '+' : ''}` })}</button>}>
        {live.error !== undefined && <FailedRead error={live.error} retry={retry} />}
        {failed}
        <div className="-mx-4 mb-1 empty:hidden">
          <RefsContext.Provider value={refs}>
            <PendingContext.Provider value={pendings}>
              <SeenContext.Provider value={seen}>
                <OpenedContext.Provider value={opened}>{(all ? rows : rows.slice(-1)).map(m => <ListedRow key={m.draft ?? m.id} m={m} at={false} />)}</OpenedContext.Provider>
              </SeenContext.Provider>
            </PendingContext.Provider>
          </RefsContext.Provider>
        </div>
        {open && (
          <OpenBoxContext.Provider value={box}>
            <Composer place={at} agents={agents} outbox={outbox} kind={waits ? 'ask' : asker || read?.some(toUser) ? 'reply' : 'write'} talk={{ of, asker: to?.id }} />
          </OpenBoxContext.Provider>
        )}
      </Block>
    </div>
  )
}
