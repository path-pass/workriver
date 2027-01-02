// The right column (page.md 3.1, 7): the conversation of what is picked, and "needs you" as
// a second choice on top, with no number on its label. The title line says whose conversation
// it is; under it, the channel's list (chat/). "Needs you" is over every project
// (attention/Needs.tsx), so it is reached with nothing picked too.
import { useContext, useState, type ReactNode } from 'react'
import { Button } from '@/ui/primitives/button'
import { remember } from '@/lib/storage'
import { Switch } from '@/ui/primitives/switch'
import { keptText } from './kept'
import { ShowBetweenAgents } from '../chat/Channel'
import { visible } from '@/content/visible'
import { Tip } from '@/ui/Tip'
import { cn } from '@/lib/utils'
import { contentLang } from '@/i18n'
import * as calls from '../api/calls'
import { isNotHere } from '../api/client'
import { useLive } from '../api/useLive'
import type { Intent } from '../api/wire'
import type { Address, Right as RightChoice } from './address'
import { FailedRead, Placeholder } from './frames'
import { useMarkdown } from './MarkdownView'
import { CHOICE } from './roles'
import { go } from './route'
import { useAppText } from './text'
import { useAgents } from '../chat/agents'
import { RowContext } from '../chat/Message'
import { useOutboxes } from '../chat/outbox'
import { useWaited } from '../lib/waited'
import { SharedProjects } from '../projects/shared'
import { ReopenDialog } from '../projects/acts'
import { useProjectsText } from '../projects/text'
import { Conversation as Talking, TaskThread, Thread, type Back, type Talk } from '../chat/Thread'
import { Needs } from '../attention/Needs'

// The name it was first kept under: the choice made then stands.
const BETWEEN_AGENTS = 'workriver.next.agent-notices'

/** The place whose conversation the right column shows: a project's channel, an intent's. */
export interface Conversation {
  project: string
  intent?: string
}

export function Right({ address, conversation }: { address: Address; conversation: Conversation | null }) {
  const { t } = useAppText()
  const right: RightChoice = 'right' in address && address.right === 'needs' ? 'needs' : 'conversation'
  const message = 'message' in address ? address.message : undefined
  const pick = (r: RightChoice) => {
    if (address.kind === 'unknown' || address.kind === 'sign-in') return
    // The conversation is as it was: the address keeps it beside this choice.
    if (r !== right) go({ ...address, right: r === 'needs' ? 'needs' : undefined })
  }
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div role="tablist" className="flex flex-none gap-4 border-b border-line px-4 pt-2 text-sm">
        {(['conversation', 'needs'] as const).map(r => (
          <button
            key={r}
            type="button"
            role="tab"
            aria-selected={right === r}
            className={cn('-mb-px border-b-2 pb-2', right === r ? cn(CHOICE, 'border-[var(--mark)]') : 'border-transparent text-ink-2 hover:text-ink')}
            onClick={() => pick(r)}
          >
            {t(`right.${r}`)}
          </button>
        ))}
      </div>
      {right === 'needs' ? (
        <Needs />
      ) : conversation === null ? (
        <p className="px-4 py-6 text-sm text-ink-2">{t('pickProject')}</p>
      ) : (
        <Picked key={`${conversation.project}/${conversation.intent ?? ''}`} address={address} conversation={conversation} message={message} />
      )}
    </div>
  )
}

/**
 * The title line and the channel's list, or a thread in its place (the address's `thread`, or
 * the thread of its `task`). An intent's channel is usable once it is delegated
 * (chat.md 1): the list is read when the intent read says it has a machine, with the list's
 * placeholder until that read answers; a draft says it has none yet, and its list comes when
 * the intent's notice says it was delegated. A project's channel is read at once.
 */
function Picked({ address, conversation, message }: { address: Address; conversation: Conversation; message?: string }) {
  const { t } = useAppText()
  const [between, setBetween] = useState(() => keptText(BETWEEN_AGENTS) === 'show')
  const key = conversation.intent ? `intent:${conversation.intent}` : `project:${conversation.project}`
  const live = useLive(
    `title:${key}`,
    ['projects', 'work'],
    async () => {
      if (!conversation.intent) return { kind: 'project' as const, project: (await calls.project(conversation.project)).project }
      const { intent, team } = await calls.intent(conversation.intent)
      return { kind: 'intent' as const, intent, team }
    },
  )
  const d = live.data
  // A project's title is the page's own once read; its line has its height from the start, so a title
  // that comes later moves nothing under it.
  // Known of an open project alone: in an archived one no intent is reopened (W13).
  const known = useContext(SharedProjects)?.data?.items.find(p => p.id === conversation.project)?.title
  const projectTitle = (d?.kind === 'project' ? d.project.title : known) ?? '\u00a0'
  // An intent of another project than the address names is not here, as in the middle.
  const notHere = (live.error !== undefined && isNotHere(live.error)) || (d?.kind === 'intent' && d.intent.project !== conversation.project)
  const channel = conversation.intent === undefined || (d?.kind === 'intent' && d.intent.machine !== null && !notHere)
  return (
    <>
      <div className="flex-none border-b border-line px-4 py-2 text-xs text-ink-2" data-conversation-title="">
        {notHere ? (
          <span data-not-here="">{t('notHere')}</span>
        ) : live.error !== undefined ? (
          <FailedRead error={live.error} retry={live.retry} />
        ) : (
          <>
            {conversation.intent === undefined && (
              <>
                <b className="text-ink" lang={contentLang(projectTitle)}>
                  {visible(projectTitle)}
                </b>{' '}
                · {t('projectChannel')}
              </>
            )}
            {d?.kind === 'intent' && (
              <>
                <span className="font-mono">i{d.intent.no}</span>{' '}
                <b className="text-ink" lang={contentLang(d.intent.title)}>
                  {visible(d.intent.title)}
                </b>{' '}
                · {t('intentChannel')}
              </>
            )}
            {channel && (
              <Tip text={t('betweenAgents.tip')}>
              <label className="mt-1 flex w-fit cursor-pointer items-center gap-2">
                <Switch
                  size="sm"
                  aria-label={t('betweenAgents.shown')}
                  checked={between}
                  onCheckedChange={show => {
                    setBetween(show)
                    remember(BETWEEN_AGENTS, show ? 'show' : 'hide')
                  }}
                />
                {t(between ? 'betweenAgents.shown' : 'betweenAgents.folded')}
              </label>
              </Tip>
            )}
          </>
        )}
      </div>
      {/* A jump (the address names a message) opens the list anew, around it. */}
      {channel ? (
        <ShowBetweenAgents value={between}>
          <Shown
            address={address}
            conversation={conversation}
            intentNo={d?.kind === 'intent' ? `i${d.intent.no}` : undefined}
            title={d?.kind === 'intent' ? `i${d.intent.no} ${d.intent.title}` : projectTitle}
            open={d?.kind !== 'intent' || d.intent.state === 'delegated'}
            footer={known !== undefined && d?.kind === 'intent' && d.team?.state === 'finished' && (d.intent.state === 'delegated' || d.intent.state === 'done') && <ReopenHere intent={d.intent} />}
            message={message}
          />
        </ShowBetweenAgents>
      ) : d === undefined && live.error === undefined ? (
        // The list's placeholder (page.md 11) while the intent's read waits.
        <Placeholder />
      ) : (
        d?.kind === 'intent' &&
        !notHere && (
          <p className="px-4 py-6 text-sm text-ink-2" data-no-channel="">
            {t('noChannel')}
          </p>
        )
      )}
    </>
  )
}

/**
 * The channel's list, or one of its threads in its place, each with its box (none in an ended
 * intent's channel: it is read only). What is not written yet is the page's (outbox.ts).
 */
function Shown({ address, conversation, intentNo, title, open, message, footer }: { address: Address; conversation: Conversation; intentNo?: string; title: string; open: boolean; message?: string; footer?: ReactNode }) {
  const agents = useAgents(conversation.project, conversation.intent)
  const outboxes = useOutboxes()
  // Late names and formatting can both change row heights under a reader at the end.
  const [markdown] = useMarkdown()
  const waited = useWaited()
  const named = agents.byId !== undefined || agents.error !== undefined
  const ready = waited || (named && markdown !== undefined)
  if (address.kind !== 'project' && address.kind !== 'intent') return null
  const talk: Talk = { agents, outboxes, open, ready }
  const task = address.kind === 'intent' ? address.task : undefined
  // Back from a thread the middle keeps its task: only the right column changes.
  const channel: Address = { ...address, thread: undefined, message: undefined, ...(task !== undefined && { talk: 'channel' }) }
  const back: Back = { intent: intentNo, go: () => go(channel) }
  if (task !== undefined && address.kind === 'intent' && address.talk === undefined && conversation.intent !== undefined) return <TaskThread key={task} of={{ ...conversation, intent: conversation.intent }} task={task} at={message} back={back} talk={talk} />
  if (address.thread !== undefined) return <Thread of={conversation} root={address.thread} at={message} back={back} talk={talk} />
  return (
    <RowContext.Provider value={{ openThread: root => go({ ...address, thread: root, message: undefined }) }}>
      <Talking of={conversation} at={message} talk={talk} intentNo={intentNo} about={title} footer={footer} />
    </RowContext.Provider>
  )
}

function ReopenHere({ intent }: { intent: Intent }) {
  const { t } = useProjectsText()
  const [open, setOpen] = useState(false)
  return (
    <div className="flex flex-none items-center gap-3 border-t border-line px-3 py-2 text-xs text-ink-2">
      <span className="flex-1">{t(intent.state === 'done' ? 'reopen.done' : 'reopen.finished')}</span>
      <Button size="xs" variant="outline" onClick={() => setOpen(true)}>{t('acts.reopen')}</Button>
      {open && <ReopenDialog intent={intent} onClose={() => setOpen(false)} />}
    </div>
  )
}
