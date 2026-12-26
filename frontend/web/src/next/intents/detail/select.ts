// A task's work as its panel reads it.
import type { useIntentText } from '../text'
import type { Finding, Task } from './types'

type T = ReturnType<typeof useIntentText>['t']

export const SEVERITIES = ['P1', 'P2', 'P3']

export const findingsOf = (n: Task): Finding[] => n.output.findings ?? []

/** A review's or a gate's kind, in words. */
export const finderLabel = (t: T, n: Task): string =>
  n.kind === 'gate' ? t('kind.gate') : t('kind.review')

/** Finished work handed in with no check run. */
export const untested = (n: Task) => n.kind === 'implement' && !n.research && n.state === 'done' && !n.output.evidence.length
