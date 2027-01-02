// What a task is called and which icon it has, by its kind and its own kind (a review's reviewer,
// a gate's): one place for the flow, its panel, a message's card and "needs you".
import type { GateResult, TaskRow } from '../api/wire'
import type { Look } from './graph'
import type { useIntentText } from './text'

type T = ReturnType<typeof useIntentText>['t']
export type Kinded = Pick<TaskRow, 'kind' | 'subkind' | 'choice'>

/** A try-out or a design without options asks whether the work is acceptable. */
export const asksForApproval = (n: Kinded) => !n.choice && (n.subkind === 'test' || n.subkind === 'decide')

/** A merge gate asks for a yes or a no to one commit: neither answer says of work that it is done or has a problem. */
export const asksForMerge = (n: Kinded) => n.subkind === 'merge'

export function gateResult(t: T, n: Kinded | undefined, result: GateResult): string {
  if (n && asksForMerge(n) && result !== 'answered') return t(result === 'done' ? 'gate.yes' : 'gate.no')
  if (n && asksForApproval(n) && result !== 'answered') return t(result === 'done' ? 'gate.ok' : 'gate.needsChanges')
  return t(`gate.${result}`)
}

/** A kind's words. A name of its own that the page does not know is drawn as its kind's. */
export function kindName(t: T, n: Kinded): string {
  if (n.choice) return t('gate.choice')
  switch (n.subkind) {
    case 'code-review':
    case 'security-review':
    case 'architecture-review':
      return t(`reviewer.${n.subkind}`)
    case 'deploy':
    case 'test':
    case 'decide':
    case 'merge':
      return t(`gate.${n.subkind}`)
  }
  return n.kind === 'tests' ? t('reviewer.test') : t(`kind.${n.kind}`)
}

/** The same where a line is too narrow for a reviewer's whole name (a node): a word that tells the three apart. */
export function kindShort(t: T, n: Kinded): string {
  switch (n.subkind) {
    case 'code-review':
    case 'security-review':
    case 'architecture-review':
      return t(`reviewerShort.${n.subkind}`)
  }
  return kindName(t, n)
}

/** What a commit that is no task's is called, by how it is drawn; of any other look nothing. */
export const looseName = (t: T, look: Look) => (look === 'loose' ? t('graph.unregistered') : look === 'quiet' ? t('graph.commit') : undefined)

/** Its icon: a review's, a gate's; else what became of the work, but of a design or research at rest its own. */
export function kindIcon(n: Kinded, look: Look): string {
  if (look === 'loose') return 'no'
  if (look === 'quiet') return 'commit'
  switch (n.kind) {
    case 'review': return 'code-review'
    case 'tests': return 'test'
    case 'gate': return asksForMerge(n) ? 'merge' : n.subkind === 'deploy' || n.subkind === 'decide' ? `gate-${n.subkind}` : 'gate-test'
    case 'design':
    case 'research':
      if (look === 'done' || look === 'todo') return n.kind
  }
  return look === 'done' ? 'check' : look === 'doing' ? 'pen' : 'ring'
}
