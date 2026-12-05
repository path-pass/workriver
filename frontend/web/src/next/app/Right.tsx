// The right column (page.md 3.1, 7): the conversation of what is picked, and "needs you" as
// a second choice on top, with no number on its label. The title line says whose conversation
// it is; under it, the channel's list (chat/). "Needs you" is a later slice's (views.ts).
import { cn } from '@/lib/utils'
import { contentLang } from '@/i18n'
import * as calls from '../api/calls'
import { useLive } from '../api/useLive'
import type { Address, Right as RightChoice } from './address'
import { FailedRead, isNotHere, Later, Placeholder } from './frames'
import { CHOICE } from './roles'
import { go } from './route'
import { useAppText } from './text'
import { Channel } from '../chat/Channel'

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
    if (address.kind === 'home' || address.kind === 'unknown' || address.kind === 'sign-in') return
    go({ ...address, right: r === 'needs' ? 'needs' : undefined })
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
        <Later what="needs" />
      ) : conversation === null ? (
        <p className="px-4 py-6 text-sm text-ink-2">{t('pickProject')}</p>
      ) : (
        <Picked key={`${conversation.project}/${conversation.intent ?? ''}`} conversation={conversation} message={message} />
      )}
    </div>
  )
}

/**
 * The title line and the channel's list. An intent's channel is usable once it is delegated
 * (chat.md 1): the list is read when the intent read says it has a machine, with the list's
 * placeholder until that read answers; a draft says it has none yet, and its list comes when
 * the intent's notice says it was delegated. A project's channel is read at once.
 */
function Picked({ conversation, message }: { conversation: Conversation; message?: string }) {
  const { t } = useAppText()
  const key = conversation.intent ? `intent:${conversation.intent}` : `project:${conversation.project}`
  const live = useLive(
    `title:${key}`,
    ['projects', 'work'],
    conversation.intent ? { project: conversation.project, intent: conversation.intent } : { project: conversation.project },
    async () => (conversation.intent ? { kind: 'intent' as const, intent: (await calls.intent(conversation.intent)).intent } : { kind: 'project' as const, project: (await calls.project(conversation.project)).project }),
  )
  const d = live.data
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
            {d?.kind === 'project' && (
              <>
                <b className="text-ink" lang={contentLang(d.project.title)}>
                  {d.project.title}
                </b>{' '}
                · {t('projectChannel')}
              </>
            )}
            {d?.kind === 'intent' && (
              <>
                <span className="font-mono">i{d.intent.no}</span>{' '}
                <b className="text-ink" lang={contentLang(d.intent.title)}>
                  {d.intent.title}
                </b>{' '}
                · {t('intentChannel')}
              </>
            )}
          </>
        )}
      </div>
      {/* A jump (the address names a message) opens the list anew, around it. */}
      {channel ? (
        <Channel key={message ?? ''} of={conversation} at={message} />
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
