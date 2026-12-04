// The right column (page.md 3.1, 7): the conversation of what is picked, and "needs you" as
// a second choice on top, with no number on its label. Both are later slices' (views.ts): the
// title line says whose conversation it is; its body is the frame.
import { cn } from '@/lib/utils'
import { contentLang } from '@/i18n'
import * as calls from '../api/calls'
import { useLive } from '../api/useLive'
import type { Address, Right as RightChoice } from './address'
import { FailedRead, isNotHere, Later } from './frames'
import { CHOICE } from './roles'
import { go } from './route'
import { useAppText } from './text'

/** The place whose conversation the right column shows: a project's channel, an intent's. */
export interface Conversation {
  project: string
  intent?: string
}

export function Right({ address, conversation }: { address: Address; conversation: Conversation | null }) {
  const { t } = useAppText()
  const right: RightChoice = 'right' in address && address.right === 'needs' ? 'needs' : 'conversation'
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
        <>
          <ConversationTitle key={`${conversation.project}/${conversation.intent ?? ''}`} conversation={conversation} />
          <Later what="conversation" />
        </>
      )}
    </div>
  )
}

function ConversationTitle({ conversation }: { conversation: Conversation }) {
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
  return (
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
  )
}
