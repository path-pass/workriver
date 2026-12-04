// A list of steps for the user to do by hand, each command copyable: a gate's or a chore's
// steps on the present page, and the sign-in page's one command on both pages.
import { Button } from '@/ui/primitives/button'
import { contentLang, useT } from '@/i18n'
import { Tip } from '@/ui/Tip'
import { Icon } from '@/ui/Icon'
import { CopyButton } from '@/ui/CopyButton'
import type { ReactNode } from 'react'

/** One step: what to do, and the command that does it. */
export interface Step {
  text: string;
  command?: string;
}

/**
 * What an agent prepared for the user to do by hand: the same for a gate and for a chore.
 * With `onRun`, each command also has "Run", which asks to run it as the user. A step of the
 * page's own (the start guide) may carry a button of the page's (`action`) before its command.
 */
export function Steps({ steps, onRun }: { steps: (Step & { action?: ReactNode })[]; onRun?: (command: string, step: number) => void }) {
  const { t } = useT()
  return (
    <ol className="steps">
      {steps.map((s, k) => (
        <li key={k}>
          <span className="whitespace-pre-line" lang={contentLang(s.text)}>{s.text}</span>
          {s.action && <div className="mt-1.5">{s.action}</div>}
          {s.command && (
            <div className="cmd">
              <code>{s.command}</code>
              <CopyButton text={s.command} />
              {onRun && (
                <Tip text={t('run.buttonFor', { command: s.command })}>
                  <Button variant="ghost" size="xs" className="flex-none rounded-sm" aria-label={t('run.buttonFor', { command: s.command })} onClick={() => onRun(s.command!, k + 1)}>
                    <Icon name="play" className="size-3" />{t('run.button')}
                  </Button>
                </Tip>
              )}
            </div>
          )}
        </li>
      ))}
    </ol>
  )
}

