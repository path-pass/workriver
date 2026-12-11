// A project with no intent (page.md 6.1): the line that says how one starts, while the project
// has no intent under way and none ended, whatever its to-dos hold (the manager's answer for
// P7). Under way: the page's one read of the projects (shared); ended: the ended list, read
// only while none is under way. Not the sidebar: on `year` it is the slow read of the page.
import * as calls from '../api/calls'
import { useLive } from '../api/useLive'
import { useProjects } from './shared'
import { useProjectsText } from './text'

export function NoIntents({ project }: { project: string }) {
  const { t } = useProjectsText()
  const p = useProjects().data?.items.find(x => x.id === project)
  const none = p !== undefined && p.under_way === 0
  const ended = useLive(none ? `ended:${project}` : null, ['work'], () => calls.endedIntents(project))
  if (!none || ended.data === undefined || ended.data.length > 0) return null
  return (
    <p className="flex-none border-b border-line px-5 py-2 text-sm text-ink-2" data-no-intents="">
      {t('noIntentsYet')}
    </p>
  )
}
