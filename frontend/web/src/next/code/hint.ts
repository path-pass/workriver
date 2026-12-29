// The one quiet line of a line's code (machines.md 5.6): why it may not be the newest, or that
// newer code waits for "read again". Nothing while all is well. The service gives the facts
// (`LineCode`); which of them is said, and in what words, is decided here.
import { visible } from '@/content/visible'
import { shortTime } from '../agents/line'
import { useApiText } from '../api/text'
import type { CodeReason, Line, LineCode } from '../api/wire'
import { useCodeText } from './text'

/** The reasons with words of their own; the others share a sentence that sends the reader to the log. */
const REASONS = ['no_base', 'partial', 'timed_out', 'no_root', 'other_format', 'refused', 'other'] as const

/** What to say of `line`'s code. `shown`: the pair of commits the reader has before them, if any. */
export function useHint(): (line: Line, there: LineCode, shown: string | undefined) => string | null {
  const { t, lang } = useCodeText()
  const { t: api } = useApiText()
  // Its machine is the one it failed on, which may be the always-on one and not the line's.
  const why = ({ kind: of, machine, found, required, detail }: CodeReason, line: Line) => {
    if (of === 'no_git') return api('codes.diff_no_git', { machine, required })
    if (of === 'git_too_old') return api('codes.diff_git_too_old', { machine, found, required })
    const kind = REASONS.find(k => k === of)
    return kind ? t(`why.${kind}`, { machine, base: line.base ?? 'HEAD', detail }) : t('why.rare')
  }
  const say = (line: Line, { copy, failed, machine: m }: LineCode, shown: string | undefined): string | null => {
    const has = copy.state === 'held' || shown !== undefined
    // First: it is the reader's to take, and what else holds is said once they have.
    if (shown !== undefined && copy.state === 'held' && copy.pair !== shown) return t('hint.newer')
    const machine = m?.name ?? ''
    if (m?.link.state === 'cut_off') return t(has ? 'hint.cut' : 'hint.cutNone', { machine, time: shortTime(m.link.since_ms, lang) })
    if (m?.link.state === 'too_old') return t('hint.tooOld', { machine })
    if (m?.link.state === 'removed') return has ? t('hint.removed', { machine }) : t('hint.never')
    if (failed) return t(has ? 'hint.failed' : 'hint.failedNone', { why: why(failed, line) })
    if (copy.state === 'held') return copy.current ? null : t('hint.before')
    // A copy lost while its code is shown is brought again by itself.
    if (shown !== undefined) return copy.state === 'none' ? null : api('codes.diff_unreadable')
    return copy.state === 'none' && line.state !== 'open' ? t('hint.never') : null
  }
  return (...of) => {
    const words = say(...of)
    return words && visible(words)
  }
}
