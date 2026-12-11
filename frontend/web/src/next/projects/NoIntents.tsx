// A project with no intent (page.md 6.1): the line that says how one starts, while the project
// has no intent under way and none ended, whatever its to-dos hold (the manager's answer for
// P7). Both counts are on the project's row of the page's one read of the projects (shared).
import { useProjects } from './shared'
import { useProjectsText } from './text'

export function NoIntents({ project }: { project: string }) {
  const { t } = useProjectsText()
  const p = useProjects().data?.items.find(x => x.id === project)
  if (p === undefined || p.under_way > 0 || p.ended > 0) return null
  return (
    <p className="flex-none border-b border-line px-5 py-2 text-sm text-ink-2" data-no-intents="">
      {t('noIntentsYet')}
    </p>
  )
}
