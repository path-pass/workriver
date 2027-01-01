// The old page's button that opens an agent's terminal view (its AgentContext): kept apart from
// the mark (Mark.tsx), which both pages share.
import { useContext } from 'react'
import { Button } from '@/ui/primitives/button'
import { useT } from '@/i18n'
import { cn } from '@/lib/utils'
import { AgentContext } from './context'
import { Tip } from '@/ui/Tip'
import { Icon } from '@/ui/Icon'

/** Opens the agent's terminal view on the page. A click target of its own, so it never also picks a row. */
export function TerminalButton({ agent, session, machine, className }: { agent: string; session?: string | null; machine?: string; className?: string }) {
  const { t } = useT()
  const { view } = useContext(AgentContext)
  return (
    <Tip text={t('terminal.open')}>
      <Button
        variant="ghost"
        size="icon-xs"
        className={cn('flex-none', className)}
        aria-label={t('terminal.openFor', { agent })}
        onClick={e => { e.stopPropagation(); view({ name: agent, session, machine }) }}
      >
        <Icon name="terminal" className="size-3.5" />
      </Button>
    </Tip>
  )
}
