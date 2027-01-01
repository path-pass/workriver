// A task's work as its panel reads it.
import type { useIntentText } from '../text'
import { kindName } from '../kinds'
import type { Finding, Task } from './types'

type T = ReturnType<typeof useIntentText>['t']

export const SEVERITIES = ['P1', 'P2', 'P3']

export const findingsOf = (n: Task): Finding[] => n.output.findings ?? []

/** A task's kind, in words. */
export const finderLabel = (t: T, n: Task): string =>
  kindName(t, n.its)

/** Finished work handed in with no check run. */
export const untested = (n: Task) => n.its.kind === 'implement' && n.state === 'done' && !n.output.evidence.length
