// The steps an agent prepared for the user to do by hand, and how a step's command asks to
// run: the shell supplies RunContext; RunSteps hands it each step.
import type { Step } from '@/work/types'
import { createContext, useContext } from 'react'
import { Steps } from '@/ui/Steps'
import type { RunAsk } from './types'

export { Steps }

/** Asks to run a command (opens the confirm dialog); App provides it. */
export const RunContext = createContext<(a: RunAsk) => void>(() => {})

/** A gate's or chore's steps, each command with "Run" next to its copy button. */
export function RunSteps({ steps, ask }: { steps: Step[]; ask: Omit<RunAsk, 'command'> }) {
  const run = useContext(RunContext)
  return <Steps steps={steps} onRun={(command, step) => run({ ...ask, command, step })} />
}
