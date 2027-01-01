// The state block (page.md 5.3), at the head of an agent's output: what its line cuts, whole.
// Its height is always the same. The link to the message it is held at has its own place, over
// the facts, and keeps the message it was drawn with until the user takes the new one; the facts
// scroll by themselves in three lines, first why the message last asked for could not be opened.
import { useRef, useState } from 'react'
import { CopyButton } from '@/ui/CopyButton'
import { cn } from '@/lib/utils'
import { details, useRefusalWords } from '../../app/frames'
import { useOpening } from '../../app/openMessage'
import { Placed } from '../../app/Placed'
import { useAppText } from '../../app/text'
import { useSaid, type About } from '../said'
import { useAgentsText } from '../text'

export function StateBlock({ onMessage, ...about }: About & { onMessage: (message: string) => Promise<void> }) {
  const { t } = useAgentsText()
  const { t: app } = useAppText()
  const { whole, held } = useSaid(about)
  const [link, setLink] = useState<string | null>(null)
  const now = held?.message ?? null
  if (link === null && now !== null) setLink(now)
  const region = useRef<HTMLDivElement>(null)
  // Back to the agent's name, from where the block was opened.
  const leave = () => region.current?.closest('[data-agents], [data-manager]')?.querySelector<HTMLElement>(`li[data-agent="${about.agent.id}"] [data-pick]`)?.focus()
  const opening = useOpening(onMessage)
  const refusal = useRefusalWords()
  // Both are among the facts, in this order.
  const errors = [opening.refused, about.acted.error].filter(e => e !== null)
  return (
    <div className="flex-none border-b border-line px-4 py-1.5 text-xs" data-state-block="">
      <div className="flex h-6 items-center gap-2">
        <Placed name="heldLink" link offered={link !== null} target={link} onAct={m => m !== null && opening.open(m)} className="min-w-0 truncate">
          <span data-message-link={link ?? undefined}>{t('heldLink')}</span>
        </Placed>
        <span className="ml-auto flex w-[104px] flex-none justify-end">{errors.length > 0 && <CopyButton text={errors.map(details).join('\n')} label={app('copyDetails')} />}</span>
        <Placed
          name="redrawLink"
          link
          offered={link !== null && link !== now}
          target={null}
          onAct={() => {
            setLink(now)
            region.current?.focus()
          }}
          className="flex-none"
        >
          {t('redraw')}
        </Placed>
      </div>
      <div ref={region} role="group" tabIndex={0} aria-label={t('state')} className="h-12 overflow-y-auto leading-4 wrap-anywhere" onKeyDown={e => e.key === 'Escape' && leave()} data-facts="">
        {opening.refused !== null && <p role="alert">{refusal(opening.refused)}</p>}
        {whole.map((f, i) => (
          <span key={f.id} className={cn(f.tone)}>
            {i > 0 && <span className="text-ink-2"> · </span>}
            {f.text}
          </span>
        ))}
      </div>
    </div>
  )
}
