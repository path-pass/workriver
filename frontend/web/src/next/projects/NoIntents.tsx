// A project with no intent (page.md 6.1): the line that says how one starts, while the project
// has no intent under way and none ended, whatever its to-dos hold (the manager's answer for
// P7). Read from the project's sidebar (R1), which has both.
import * as calls from '../api/calls'
import { useLive } from '../api/useLive'
import { useProjectsText } from './text'

export function NoIntents({ project }: { project: string }) {
  const { t } = useProjectsText()
  const live = useLive(`no-intents:${project}`, ['work'], () => calls.sidebar(project))
  const side = live.data
  if (!side || side.items.length > 0 || side.ended > 0) return null
  return (
    <p className="flex-none border-b border-line px-5 py-2 text-sm text-ink-2" data-no-intents="">
      {t('noIntentsYet')}
    </p>
  )
}
